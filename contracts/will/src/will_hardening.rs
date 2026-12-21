//! Read-only hardening helpers (`hd_*`).
//!
//! These are pure checks with no storage access and no new entrypoints, so
//! they cannot change contract behavior. They exist so tests and tooling can
//! assert invariants that the contract enforces on write, and so deadline
//! math can be done without unchecked arithmetic (the entrypoints compute
//! `now + checkin_period_days * SECONDS_PER_DAY` directly; this is safe only
//! because `MAX_PERIOD_DAYS` bounds the period).
#![allow(dead_code)]

use crate::{Allocation, Will, MAX_BALANCE, MAX_BENEFICIARIES, MAX_PERIOD_DAYS, SECONDS_PER_DAY};

/// Deadline `last_checkin + period_days * 86_400`, or `None` on overflow or
/// when `period_days` is 0 or above `MAX_PERIOD_DAYS`.
pub(crate) fn hd_checked_deadline(last_checkin: u64, period_days: u64) -> Option<u64> {
    if period_days == 0 || period_days > MAX_PERIOD_DAYS {
        return None;
    }
    period_days
        .checked_mul(SECONDS_PER_DAY)
        .and_then(|secs| last_checkin.checked_add(secs))
}

/// True when `amount` is within `0..=MAX_BALANCE`.
pub(crate) fn hd_balance_in_range(amount: i128) -> bool {
    (0..=MAX_BALANCE).contains(&amount)
}

/// True when the `Percentage` entries (if any) sum to exactly 10,000 bps and
/// none is zero. A list with no `Percentage` entries passes.
pub(crate) fn hd_percentages_valid(will: &Will) -> bool {
    let mut sum: u64 = 0;
    let mut any = false;
    for b in will.beneficiaries.iter() {
        if let Allocation::Percentage(bp) = b.allocation {
            if bp == 0 {
                return false;
            }
            any = true;
            sum = match sum.checked_add(bp as u64) {
                Some(s) => s,
                None => return false,
            };
        }
    }
    !any || sum == 10_000
}

/// Combined structural check: beneficiary count, percentage total, legacy
/// `balance` mirror and every per-token balance in range, and a valid period
/// relationship (`0 < grace < checkin <= MAX_PERIOD_DAYS`).
pub(crate) fn hd_will_well_formed(will: &Will) -> bool {
    if will.beneficiaries.len() > MAX_BENEFICIARIES || !hd_percentages_valid(will) {
        return false;
    }
    if !hd_balance_in_range(will.balance) {
        return false;
    }
    for (_, amount) in will.balances.iter() {
        if !hd_balance_in_range(amount) {
            return false;
        }
    }
    will.checkin_period_days > 0
        && will.checkin_period_days <= MAX_PERIOD_DAYS
        && will.grace_period_days < will.checkin_period_days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_checked() {
        assert_eq!(hd_checked_deadline(10, 1), Some(10 + 86_400));
        assert_eq!(hd_checked_deadline(u64::MAX, 1), None);
        assert_eq!(hd_checked_deadline(0, 0), None);
        assert_eq!(hd_checked_deadline(0, MAX_PERIOD_DAYS + 1), None);
        assert_eq!(
            hd_checked_deadline(0, MAX_PERIOD_DAYS),
            Some(MAX_PERIOD_DAYS * 86_400)
        );
    }

    #[test]
    fn balance_range() {
        assert!(hd_balance_in_range(0));
        assert!(hd_balance_in_range(MAX_BALANCE));
        assert!(!hd_balance_in_range(-1));
        assert!(!hd_balance_in_range(MAX_BALANCE + 1));
    }
}
