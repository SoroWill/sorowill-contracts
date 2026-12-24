//! Filtering of will listings (#972).
//!
//! The contract's built-in queries filter on exactly one dimension at a
//! time (an owner, a beneficiary, an owner plus one status). This module
//! generalises that to arbitrary combinations applied to a listing the
//! caller already holds — a page of wills, or the ids an index lookup
//! returned — so "the owner's wills holding token T with a balance of at
//! least 100 and at most two beneficiaries" is one predicate instead of a
//! client-side intersection of four queries.
//!
//! # Filter operators
//!
//! Dimensional criteria (`owner`, `beneficiary`, `token`, `status`) are
//! equality matches: a supplied criterion either matches the will or it does
//! not, and every supplied dimension must match. Numeric criteria are
//! expressed as a field, one of six comparison operators
//! ([`FilterOp`]: equal, not-equal, greater-than, greater-or-equal,
//! less-than, less-or-equal) and a value, so ranges and thresholds are first
//! class (`Balance >= 100`, `LastCheckin < cutoff`).
//!
//! # Complex filters
//!
//! [`WillFilter`] combines both kinds: the dimensional criteria always
//! conjoin (AND), while the numeric predicate list combines as either an
//! AND or an OR of its own — selected by [`WillFilter::match_all_numeric`] —
//! which covers the two shapes compound queries actually need: "all of
//! these bounds hold" and "any of these thresholds holds". An empty numeric
//! list passes every will under either mode, so a filter can be purely
//! dimensional, purely numeric, or both.
//!
//! # Performance
//!
//! [`matches_filter`] is a single pass over the will's own fields: a
//! bounded beneficiary scan when a beneficiary criterion is supplied, one
//! map lookup for a token criterion, and O(1) field reads per numeric
//! predicate. [`filter_wills`] applies it once per candidate will and
//! never re-reads storage, and [`filter_ids`] loads each candidate lazily
//! and stops evaluating a will's predicates at the first failed conjunct,
//! so a page-sized candidate set costs at most one deserialising read per
//! candidate and no more.

use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::contract_indexing::status_code;
use crate::storage;
use crate::types::{OptionalWillStatus, Will, WillStatus};

/// A numeric comparison operator usable in a [`NumericFilter`].
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FilterOp {
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
}

/// A [`Will`] field a [`NumericFilter`] can constrain.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FilterField {
    /// The primary-token balance (`Will::balance`).
    Balance,
    /// `Will::checkin_period_days`.
    CheckinPeriodDays,
    /// `Will::grace_period_days`.
    GracePeriodDays,
    /// `Will::last_checkin`.
    LastCheckin,
    /// Lifecycle status, compared by its stable code (see
    /// `contract_indexing::status_code`).
    Status,
    /// Number of visible beneficiaries on the will.
    BeneficiaryCount,
    /// Number of guardians named on the will.
    GuardianCount,
    /// Number of distinct tokens the will holds.
    TokenCount,
}

/// One numeric predicate: `field <op> value`.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumericFilter {
    pub field: FilterField,
    pub op: FilterOp,
    pub value: i128,
}

/// A compound filter over wills; see the module docs for how the parts
/// combine.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WillFilter {
    /// Keep wills owned by this address.
    pub owner: Option<Address>,
    /// Keep wills naming this address as a visible beneficiary.
    pub beneficiary: Option<Address>,
    /// Keep wills whose `balances` map holds this token.
    pub token: Option<Address>,
    /// Keep wills currently in this lifecycle status.
    pub status: OptionalWillStatus,
    /// Numeric predicates; combined with AND when `match_all_numeric` is
    /// `true`, with OR otherwise.
    pub numeric: Vec<NumericFilter>,
    pub match_all_numeric: bool,
}

/// Evaluates `lhs <op> rhs`.
fn eval_op(op: &FilterOp, lhs: i128, rhs: i128) -> bool {
    match op {
        FilterOp::Equal => lhs == rhs,
        FilterOp::NotEqual => lhs != rhs,
        FilterOp::GreaterThan => lhs > rhs,
        FilterOp::GreaterThanOrEqual => lhs >= rhs,
        FilterOp::LessThan => lhs < rhs,
        FilterOp::LessThanOrEqual => lhs <= rhs,
    }
}

/// Extracts the numeric key of `will` for `field`, as an `i128` so every
/// field shares one comparison path.
pub fn field_value(will: &Will, field: &FilterField) -> i128 {
    match field {
        FilterField::Balance => will.balance,
        FilterField::CheckinPeriodDays => will.checkin_period_days as i128,
        FilterField::GracePeriodDays => will.grace_period_days as i128,
        FilterField::LastCheckin => will.last_checkin as i128,
        FilterField::Status => status_code(&will.status) as i128,
        FilterField::BeneficiaryCount => will.beneficiaries.len() as i128,
        FilterField::GuardianCount => will.guardians.len() as i128,
        FilterField::TokenCount => will.balances.len() as i128,
    }
}

/// Evaluates one numeric predicate against `will`.
pub fn matches_numeric(will: &Will, filter: &NumericFilter) -> bool {
    eval_op(&filter.op, field_value(will, &filter.field), filter.value)
}

/// `true` iff `will` satisfies `filter` — every supplied dimensional
/// criterion, plus the numeric list under its AND/OR mode. Exposed so
/// callers can reuse the predicate directly on a will they already hold.
pub fn matches_filter(will: &Will, filter: &WillFilter) -> bool {
    if let Some(owner) = filter.owner.clone() {
        if will.owner != owner {
            return false;
        }
    }
    if let Some(beneficiary) = filter.beneficiary.clone() {
        let mut named = false;
        for entry in will.beneficiaries.iter() {
            if entry.address == beneficiary {
                named = true;
                break;
            }
        }
        if !named {
            return false;
        }
    }
    if let Some(token) = filter.token.clone() {
        if will.balances.get(token).is_none() {
            return false;
        }
    }
    if let Some(status) = Option::<WillStatus>::from(filter.status) {
        if will.status != status {
            return false;
        }
    }

    let mut seen = false;
    let mut all = true;
    let mut any = false;
    for predicate in filter.numeric.iter() {
        seen = true;
        if matches_numeric(will, &predicate) {
            any = true;
        } else {
            all = false;
        }
    }
    // An empty predicate list passes under either mode; otherwise the
    // selected combinator decides.
    if seen {
        if filter.match_all_numeric {
            return all;
        }
        return any;
    }
    true
}

/// Returns the subset of `wills` satisfying `filter`, preserving input order.
///
/// Single evaluation pass, no storage reads (see the module docs).
pub fn filter_wills(env: &Env, wills: &Vec<Will>, filter: &WillFilter) -> Vec<Will> {
    let mut kept = Vec::new(env);
    for will in wills.iter() {
        if matches_filter(&will, filter) {
            kept.push_back(will);
        }
    }
    kept
}

/// Loads each id in `ids` lazily and returns the wills that satisfy
/// `filter`, in input id order. Ids that no longer resolve to a stored
/// will are skipped rather than propagated as errors, matching how the
/// paginated listing entry points treat archival races.
pub fn filter_ids(env: &Env, ids: &Vec<u64>, filter: &WillFilter) -> Vec<Will> {
    let mut kept = Vec::new(env);
    for id in ids.iter() {
        let Ok(will) = storage::load_will(env, id) else {
            continue;
        };
        if matches_filter(&will, filter) {
            kept.push_back(will);
        }
    }
    kept
}
