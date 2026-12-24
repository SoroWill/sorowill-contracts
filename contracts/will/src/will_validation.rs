//! Will parameter validation framework (issue #915).
//!
//! Each [`MkRule`] is one named check over the inputs of `create_will`.
//! [`check`] runs every rule and returns the violated ones, so a caller gets
//! the complete list in one call instead of the first failure only. Limits are
//! the contract's own constants (`MAX_BENEFICIARIES`, `MAX_TOKENS`, ...).
//!
//! This is an advisory, read-only pre-flight: `create_will` keeps its own
//! checks and is NOT rewired to call it. The two can therefore drift; the
//! tests pin the limits used here to the crate constants.

use soroban_sdk::{
    contractimpl, contracttype, panic_with_error, symbol_short, Address, Env, Symbol, Vec,
};

use crate::will_state_machine::MkError;
use crate::{
    Allocation, Beneficiary, WillContract, WillContractArgs, WillContractClient, MAX_BALANCE,
    MAX_BENEFICIARIES, MAX_GUARDIANS, MAX_KEEPER_BOUNTY_BPS, MAX_PERIOD_DAYS, MAX_TOKENS,
};

/// Basis points that percentage allocations must add up to.
pub const MK_TOTAL_BPS: u32 = 10_000;

/// A named validation rule.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MkRule {
    NoBeneficiaries,
    TooManyBeneficiaries,
    DuplicateBeneficiary,
    PercentageOutOfRange,
    PercentageSumNot10000,
    FixedAmountNotPositive,
    NoTokens,
    TooManyTokens,
    DuplicateToken,
    TokenAmountNotPositive,
    TokenAmountTooLarge,
    CheckinPeriodOutOfRange,
    GracePeriodOutOfRange,
    TooManyGuardians,
    DuplicateGuardian,
    ThresholdInvalid,
    BountyTooHigh,
}

/// Short human-readable message (at most 9 chars) for a rule.
pub fn message(rule: MkRule) -> Symbol {
    match rule {
        MkRule::NoBeneficiaries => symbol_short!("no_benef"),
        MkRule::TooManyBeneficiaries => symbol_short!("many_benf"),
        MkRule::DuplicateBeneficiary => symbol_short!("dup_benef"),
        MkRule::PercentageOutOfRange => symbol_short!("pct_range"),
        MkRule::PercentageSumNot10000 => symbol_short!("pct_sum"),
        MkRule::FixedAmountNotPositive => symbol_short!("fix_nonps"),
        MkRule::NoTokens => symbol_short!("no_tokens"),
        MkRule::TooManyTokens => symbol_short!("many_tok"),
        MkRule::DuplicateToken => symbol_short!("dup_token"),
        MkRule::TokenAmountNotPositive => symbol_short!("tok_nonps"),
        MkRule::TokenAmountTooLarge => symbol_short!("tok_big"),
        MkRule::CheckinPeriodOutOfRange => symbol_short!("chk_range"),
        MkRule::GracePeriodOutOfRange => symbol_short!("grc_range"),
        MkRule::TooManyGuardians => symbol_short!("many_grd"),
        MkRule::DuplicateGuardian => symbol_short!("dup_grd"),
        MkRule::ThresholdInvalid => symbol_short!("thr_bad"),
        MkRule::BountyTooHigh => symbol_short!("bnty_high"),
    }
}

/// Runs every rule and returns the violated ones (empty means valid).
pub fn check(
    env: &Env,
    tokens: &Vec<(Address, i128)>,
    beneficiaries: &Vec<Beneficiary>,
    checkin_period_days: u64,
    grace_period_days: u64,
    guardians: &Vec<Address>,
    guardian_threshold: u32,
    keeper_bounty_bps: Option<u32>,
) -> Vec<MkRule> {
    let mut out: Vec<MkRule> = Vec::new(env);

    // Beneficiaries.
    let nb = beneficiaries.len();
    if nb == 0 {
        out.push_back(MkRule::NoBeneficiaries);
    }
    if nb > MAX_BENEFICIARIES {
        out.push_back(MkRule::TooManyBeneficiaries);
    } else {
        let mut dup = false;
        for i in 0..nb {
            for j in (i + 1)..nb {
                if beneficiaries.get_unchecked(i).address == beneficiaries.get_unchecked(j).address
                {
                    dup = true;
                }
            }
        }
        if dup {
            out.push_back(MkRule::DuplicateBeneficiary);
        }
        let mut pct_sum: u32 = 0;
        let mut any_pct = false;
        let mut any_fixed = false;
        let mut pct_range = false;
        let mut fixed_bad = false;
        for b in beneficiaries.iter() {
            match b.allocation {
                Allocation::Percentage(p) => {
                    any_pct = true;
                    if p == 0 || p > MK_TOTAL_BPS {
                        pct_range = true;
                    }
                    pct_sum = pct_sum.saturating_add(p);
                }
                Allocation::FixedAmount(a) => {
                    any_fixed = true;
                    if a <= 0 {
                        fixed_bad = true;
                    }
                }
            }
        }
        if pct_range {
            out.push_back(MkRule::PercentageOutOfRange);
        }
        if fixed_bad {
            out.push_back(MkRule::FixedAmountNotPositive);
        }
        // Stand-in: only enforced for all-percentage splits; mixed splits are
        // left to create_will's own rules.
        if any_pct && !any_fixed && pct_sum != MK_TOTAL_BPS {
            out.push_back(MkRule::PercentageSumNot10000);
        }
    }

    // Tokens.
    let nt = tokens.len();
    if nt == 0 {
        out.push_back(MkRule::NoTokens);
    }
    if nt > MAX_TOKENS {
        out.push_back(MkRule::TooManyTokens);
    } else {
        let mut dup = false;
        for i in 0..nt {
            for j in (i + 1)..nt {
                if tokens.get_unchecked(i).0 == tokens.get_unchecked(j).0 {
                    dup = true;
                }
            }
        }
        if dup {
            out.push_back(MkRule::DuplicateToken);
        }
        let mut nonpos = false;
        let mut big = false;
        for (_, amount) in tokens.iter() {
            if amount <= 0 {
                nonpos = true;
            }
            if amount > MAX_BALANCE {
                big = true;
            }
        }
        if nonpos {
            out.push_back(MkRule::TokenAmountNotPositive);
        }
        if big {
            out.push_back(MkRule::TokenAmountTooLarge);
        }
    }

    // Periods.
    if checkin_period_days == 0 || checkin_period_days > MAX_PERIOD_DAYS {
        out.push_back(MkRule::CheckinPeriodOutOfRange);
    }
    if grace_period_days == 0 || grace_period_days > MAX_PERIOD_DAYS {
        out.push_back(MkRule::GracePeriodOutOfRange);
    }

    // Guardians.
    let ng = guardians.len();
    if ng > MAX_GUARDIANS {
        out.push_back(MkRule::TooManyGuardians);
    } else {
        let mut dup = false;
        for i in 0..ng {
            for j in (i + 1)..ng {
                if guardians.get_unchecked(i) == guardians.get_unchecked(j) {
                    dup = true;
                }
            }
        }
        if dup {
            out.push_back(MkRule::DuplicateGuardian);
        }
    }
    // Stand-in: threshold must be 0 without guardians, else 1..=guardians.
    if (ng == 0 && guardian_threshold != 0)
        || (ng > 0 && (guardian_threshold == 0 || guardian_threshold > ng))
    {
        out.push_back(MkRule::ThresholdInvalid);
    }

    // Keeper bounty.
    if let Some(bps) = keeper_bounty_bps {
        if bps > MAX_KEEPER_BOUNTY_BPS {
            out.push_back(MkRule::BountyTooHigh);
        }
    }
    out
}

#[contractimpl]
impl WillContract {
    /// Read-only pre-flight for `create_will` inputs: returns every violated
    /// [`MkRule`] (empty when the parameters look valid).
    #[allow(clippy::too_many_arguments)]
    pub fn mk_validate_will_params(
        env: Env,
        tokens: Vec<(Address, i128)>,
        beneficiaries: Vec<Beneficiary>,
        checkin_period_days: u64,
        grace_period_days: u64,
        guardians: Vec<Address>,
        guardian_threshold: u32,
        keeper_bounty_bps: Option<u32>,
    ) -> Vec<MkRule> {
        check(
            &env,
            &tokens,
            &beneficiaries,
            checkin_period_days,
            grace_period_days,
            &guardians,
            guardian_threshold,
            keeper_bounty_bps,
        )
    }

    /// Same checks, but panics with `MkError::ValidationFailed` on any violation.
    #[allow(clippy::too_many_arguments)]
    pub fn mk_assert_valid_params(
        env: Env,
        tokens: Vec<(Address, i128)>,
        beneficiaries: Vec<Beneficiary>,
        checkin_period_days: u64,
        grace_period_days: u64,
        guardians: Vec<Address>,
        guardian_threshold: u32,
        keeper_bounty_bps: Option<u32>,
    ) {
        let violations = check(
            &env,
            &tokens,
            &beneficiaries,
            checkin_period_days,
            grace_period_days,
            &guardians,
            guardian_threshold,
            keeper_bounty_bps,
        );
        if !violations.is_empty() {
            panic_with_error!(&env, MkError::ValidationFailed);
        }
    }

    /// Short message symbol for a rule.
    pub fn mk_rule_message(_env: Env, rule: MkRule) -> Symbol {
        message(rule)
    }
}
