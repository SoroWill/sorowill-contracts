//! Contract constraint checking (#952).
//!
//! Checks a [`Will`] against the structural constraints the contract is
//! supposed to maintain at all times (bounded beneficiary/token counts,
//! non-negative balances, percentage totals), and reports every violation
//! found rather than just the first. This complements
//! [`crate::contract_validation_rules`]'s rule engine: constraints here are
//! the fixed, numeric bounds the crate already defines as constants
//! ([`MAX_BENEFICIARIES`](crate::MAX_BENEFICIARIES)), while validation
//! rules are closures that can express arbitrary logic.

use soroban_sdk::{contracttype, Env, Vec};

use crate::types::{Allocation, Will};
use crate::MAX_BENEFICIARIES;

/// One constraint that was checked, and whether it held.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Constraint {
    /// `beneficiaries.len() <= MAX_BENEFICIARIES`.
    BeneficiaryCountInBounds = 0,
    /// Every balance entry is `>= 0`.
    BalancesNonNegative = 1,
    /// `Percentage` allocations, if any are present, sum to exactly 10,000 bp.
    PercentageTotalExact = 2,
    /// The sum of `FixedAmount` allocations does not exceed the primary
    /// token's balance.
    FixedAmountWithinBalance = 3,
}

/// A constraint that failed its check.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstraintViolation {
    pub constraint: Constraint,
}

/// Checks every constraint against `will` and returns the ones violated.
pub fn check_constraints(env: &Env, will: &Will) -> Vec<ConstraintViolation> {
    let mut violations = Vec::new(env);

    if will.beneficiaries.len() > MAX_BENEFICIARIES {
        violations.push_back(ConstraintViolation {
            constraint: Constraint::BeneficiaryCountInBounds,
        });
    }

    for (_token, amount) in will.balances.iter() {
        if amount < 0 {
            violations.push_back(ConstraintViolation {
                constraint: Constraint::BalancesNonNegative,
            });
            break;
        }
    }

    let mut percentage_total: u64 = 0;
    let mut has_percentage = false;
    let mut fixed_total: i128 = 0;
    for b in will.beneficiaries.iter() {
        match b.allocation {
            Allocation::Percentage(bp) => {
                has_percentage = true;
                percentage_total += bp as u64;
            }
            Allocation::FixedAmount(amount) => {
                fixed_total = fixed_total.saturating_add(amount);
            }
        }
    }
    if has_percentage && percentage_total != 10_000 {
        violations.push_back(ConstraintViolation {
            constraint: Constraint::PercentageTotalExact,
        });
    }
    if fixed_total > will.balance {
        violations.push_back(ConstraintViolation {
            constraint: Constraint::FixedAmountWithinBalance,
        });
    }

    violations
}

/// `true` if `check_constraints` finds no violations.
pub fn satisfies_constraints(env: &Env, will: &Will) -> bool {
    check_constraints(env, will).is_empty()
}
