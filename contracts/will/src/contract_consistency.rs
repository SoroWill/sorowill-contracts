//! Consistency checks for a stored [`Will`] (#953).
//!
//! These are read-only invariant checks over a will's own fields (they do
//! not re-derive truth from any external source — that's integrity's job,
//! see `contract_integrity.rs`). A violation here means the will's fields
//! disagree with each other, which should never happen through normal
//! writes but is worth being able to detect and repair defensively.

use soroban_sdk::{Env, Vec};

use crate::errors::WillError;
use crate::storage;
use crate::types::{Allocation, Will};

/// A single detected consistency violation.
#[soroban_sdk::contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// `balance` does not match `balances[token]`.
    BalanceMirrorMismatch,
    /// The percentage-allocated beneficiaries do not sum to 10,000 bp.
    PercentageSumMismatch,
    /// A beneficiary address appears more than once.
    DuplicateBeneficiary,
}

/// Runs every consistency check against `will` and returns the violations
/// found, in a stable, deterministic order. An empty result means the will
/// is internally consistent.
pub fn check_consistency(env: &Env, will: &Will) -> Vec<Violation> {
    let mut violations = Vec::new(env);

    if will.balances.get(will.token.clone()).unwrap_or(0) != will.balance {
        violations.push_back(Violation::BalanceMirrorMismatch);
    }

    let mut percentage_total: u32 = 0;
    let mut has_percentage = false;
    for i in 0..will.beneficiaries.len() {
        if let Allocation::Percentage(bp) = will.beneficiaries.get(i).unwrap().allocation {
            has_percentage = true;
            percentage_total += bp;
        }
    }
    if has_percentage && percentage_total != 10_000 {
        violations.push_back(Violation::PercentageSumMismatch);
    }

    for i in 0..will.beneficiaries.len() {
        let addr_i = will.beneficiaries.get(i).unwrap().address;
        let mut j = i + 1;
        while j < will.beneficiaries.len() {
            if will.beneficiaries.get(j).unwrap().address == addr_i {
                violations.push_back(Violation::DuplicateBeneficiary);
                break;
            }
            j += 1;
        }
    }

    violations
}

/// Convenience: `true` iff [`check_consistency`] finds nothing wrong.
pub fn is_consistent(env: &Env, will: &Will) -> bool {
    check_consistency(env, will).is_empty()
}

/// Repairs the one mechanically-repairable violation — the legacy
/// `balance` mirror drifting from `balances[token]` — by recomputing it
/// from the authoritative `balances` map. Other violations (percentage sum,
/// duplicate beneficiaries) reflect a bad write that already happened and
/// are reported, not silently rewritten, since repairing them would require
/// guessing the owner's intent.
pub fn repair_will(env: &Env, will_id: u64) -> Result<Vec<Violation>, WillError> {
    let mut will = storage::load_will(env, will_id)?;

    let mut remaining = Vec::new(env);
    for v in check_consistency(env, &will).iter() {
        if v == Violation::BalanceMirrorMismatch {
            will.balance = will.balances.get(will.token.clone()).unwrap_or(0);
        } else {
            remaining.push_back(v);
        }
    }

    storage::save_will(env, &will);
    Ok(remaining)
}

/// Verifies that a freshly loaded will is consistent, as a read-only check
/// callable without mutating storage.
pub fn verify_will(env: &Env, will_id: u64) -> Result<Vec<Violation>, WillError> {
    let will = storage::load_will(env, will_id)?;
    Ok(check_consistency(env, &will))
}
