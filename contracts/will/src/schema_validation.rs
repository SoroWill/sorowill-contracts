//! Contract schema validation (#946).
//!
//! Validates that a [`Will`] record's shape and stored `schema_version` are
//! internally consistent before the record is trusted — e.g. before it is
//! imported via [`crate::serialization`], or before a caller relies on
//! invariants (`Will::beneficiaries` percentage total, no duplicate
//! addresses) that the rest of the contract otherwise only enforces at
//! write-time inside `create_will`/`update_beneficiaries`.
//!
//! This is deliberately a read-only check: it never panics and never touches
//! storage, so it is safe to run speculatively on any `Will` value, including
//! one that has not (or not yet) been persisted.

use crate::migration::is_supported_version;
use crate::types::{Allocation, Will};
use crate::WillError;

/// Basis points that `Allocation::Percentage` entries must sum to when at
/// least one is present. Mirrors [`crate::will_validation::MK_TOTAL_BPS`].
const TOTAL_BPS: u32 = 10_000;

/// Validates `will`'s schema version and beneficiary-list shape.
///
/// # Errors
/// - [`WillError::UnsupportedSchemaVersion`] if `will.schema_version` is
///   outside `[MIN_SUPPORTED_SCHEMA_VERSION, CURRENT_SCHEMA_VERSION]`.
/// - [`WillError::DuplicateBeneficiary`] if the same address appears twice in
///   `will.beneficiaries`.
/// - [`WillError::InvalidPercentages`] if any `Allocation::Percentage` entry
///   is zero, or if the `Percentage` entries present do not sum to exactly
///   `10_000` basis points.
/// - [`WillError::FixedAmountExceedsBalance`] if any `Allocation::FixedAmount`
///   entry is not positive.
pub fn validate_will_schema(will: &Will) -> Result<(), WillError> {
    if !is_supported_version(will.schema_version) {
        return Err(WillError::UnsupportedSchemaVersion);
    }

    let len = will.beneficiaries.len();
    for i in 0..len {
        let bi = will.beneficiaries.get(i).unwrap();
        for j in (i + 1)..len {
            let bj = will.beneficiaries.get(j).unwrap();
            if bi.address == bj.address {
                return Err(WillError::DuplicateBeneficiary);
            }
        }
    }

    let mut pct_sum: u64 = 0;
    let mut has_pct = false;
    for idx in 0..len {
        match will.beneficiaries.get(idx).unwrap().allocation {
            Allocation::Percentage(bp) => {
                has_pct = true;
                if bp == 0 {
                    return Err(WillError::InvalidPercentages);
                }
                pct_sum += bp as u64;
            }
            Allocation::FixedAmount(amount) => {
                if amount <= 0 {
                    return Err(WillError::FixedAmountExceedsBalance);
                }
            }
        }
    }
    if has_pct && pct_sum != TOTAL_BPS as u64 {
        return Err(WillError::InvalidPercentages);
    }

    Ok(())
}

/// `true` if [`validate_will_schema`] accepts `will`.
pub fn is_schema_valid(will: &Will) -> bool {
    validate_will_schema(will).is_ok()
}
