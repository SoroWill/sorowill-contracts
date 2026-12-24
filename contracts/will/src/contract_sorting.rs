//! Multi-field sorting of will listings (#971).
//!
//! Every listing entry point returns wills in ascending id order, which is
//! the right default for cursor pagination but not for presentation: a caller
//! showing an owner's wills wants, say, the largest balances first, or the
//! ones closest to their check-in deadline. This module sorts an
//! already-loaded `Vec<Will>` by any sequence of criteria
//! ([`SortSpec`]), applying them in order — the first field that differs
//! between two wills decides their relative order, and later fields only
//! break ties, exactly like a SQL `ORDER BY a, b, c`.
//!
//! # Reverse sorting
//!
//! Each criterion carries its own `descending` flag, so one call can ask for
//! "balance high-to-low, then oldest check-in first"
//! (`Balance desc, LastCheckin asc`) without sorting twice or reversing a
//! page in place — reversing a *page* would be wrong anyway, since it would
//! also invert the tie-break order instead of only the primary field.
//!
//! # Performance
//!
//! Sorting happens on the in-memory `Vec<Will>` the caller already holds —
//! typically one page of at most `storage::MAX_PAGE_SIZE` (50) entries —
//! and the comparator reads only struct fields, never storage, so a sort
//! performs no deserialising reads at all. The algorithm is a stable
//! insertion sort: worst case ~n²/2 comparisons, ~1 250 for a full
//! 50-entry page, with each comparison costing a few integer reads.
//! That is deliberately chosen over a fancier in-place sort because n is
//! page-bounded by construction, and stability guarantees two wills equal
//! under every supplied criterion keep their input (ascending-id) order, so
//! paginated clients never observe tie order flip between calls.

use core::cmp::Ordering;

use soroban_sdk::{contracttype, Env, Vec};

use crate::contract_indexing::status_code;
use crate::types::Will;

/// A field of a [`Will`] that sorting can order by.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SortField {
    /// `Will::id`, ascending id being the pagination default.
    WillId,
    /// The primary-token balance (`Will::balance`).
    Balance,
    /// `Will::checkin_period_days`.
    CheckinPeriodDays,
    /// `Will::grace_period_days`.
    GracePeriodDays,
    /// `Will::last_checkin`.
    LastCheckin,
    /// Lifecycle status, ordered by its stable code (`PendingConfirmation`
    /// first through `Settled` last — the same mapping
    /// `contract_indexing::status_code` uses for its status index keys).
    Status,
    /// Number of visible beneficiaries on the will.
    BeneficiaryCount,
    /// Number of guardians named on the will.
    GuardianCount,
}

/// One sorting criterion: a field plus a direction.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SortSpec {
    pub field: SortField,
    /// `true` orders that field high-to-low (reverse sorting).
    pub descending: bool,
}

/// Convenience constructor for an ascending [`SortSpec`].
pub fn ascending(field: SortField) -> SortSpec {
    SortSpec {
        field,
        descending: false,
    }
}

/// Convenience constructor for a descending (reverse) [`SortSpec`].
pub fn descending(field: SortField) -> SortSpec {
    SortSpec {
        field,
        descending: true,
    }
}

/// Extracts the comparable key of `will` for `field`, as an `i128` so every
/// field shares one numeric comparison path.
pub fn field_value(will: &Will, field: &SortField) -> i128 {
    match field {
        SortField::WillId => will.id as i128,
        SortField::Balance => will.balance,
        SortField::CheckinPeriodDays => will.checkin_period_days as i128,
        SortField::GracePeriodDays => will.grace_period_days as i128,
        SortField::LastCheckin => will.last_checkin as i128,
        SortField::Status => status_code(&will.status) as i128,
        SortField::BeneficiaryCount => will.beneficiaries.len() as i128,
        SortField::GuardianCount => will.guardians.len() as i128,
    }
}

/// Compares `a` against `b` under the supplied criteria sequence.
///
/// The first field whose keys differ decides the result; a criterion with
/// `descending` set inverts its own comparison only. When every criterion
/// ties, returns [`Ordering::Equal`], which the stable sort resolves by
/// leaving the two wills in their input order.
pub fn compare_wills(a: &Will, b: &Will, specs: &Vec<SortSpec>) -> Ordering {
    for spec in specs.iter() {
        let lhs = field_value(a, &spec.field);
        let rhs = field_value(b, &spec.field);
        let mut order = lhs.cmp(&rhs);
        if spec.descending {
            order = order.reverse();
        }
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Returns a copy of `wills` sorted under `specs`, using a stable insertion
/// sort (see the module docs for the performance rationale and the tie-break
/// guarantee). `wills` itself is not modified.
pub fn sort_wills(env: &Env, wills: &Vec<Will>, specs: &Vec<SortSpec>) -> Vec<Will> {
    let mut sorted = wills.clone();
    let _ = env;

    let mut i: u32 = 1;
    while i < sorted.len() {
        let mut j = i;
        while j > 0 {
            let cur = sorted.get(j).unwrap();
            let prev = sorted.get(j - 1).unwrap();
            if compare_wills(&cur, &prev, specs) == Ordering::Less {
                sorted.set(j - 1, cur);
                sorted.set(j, prev);
                j -= 1;
            } else {
                break;
            }
        }
        i += 1;
    }
    sorted
}

/// Returns only the ids of `wills` in the order [`sort_wills`] would place
/// the wills themselves — for callers that page ids and load records
/// lazily.
pub fn sort_will_ids(env: &Env, wills: &Vec<Will>, specs: &Vec<SortSpec>) -> Vec<u64> {
    let sorted = sort_wills(env, wills, specs);
    let mut ids = Vec::new(env);
    for will in sorted.iter() {
        ids.push_back(will.id);
    }
    ids
}
