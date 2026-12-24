//! MEV protection for value-moving calls (#866).
//!
//! A will's payouts and swaps happen in transactions that anyone can watch in
//! the mempool. This module gives each such call caller-chosen bounds:
//!
//! - **Slippage limit.** [`check_slippage`] fails with
//!   [`WillError::SlippageExceeded`] when the executed amount is worse than
//!   the quoted amount by more than `max_slippage_bps`.
//! - **Price protection.** [`check_min_out`] enforces an absolute floor, and
//!   [`check_deadline`] rejects a transaction that sat in the queue past the
//!   caller's deadline ([`WillError::TxExpired`]), so a delayed transaction
//!   cannot execute at a stale price.
//! - **MEV detection.** [`observe`] records which actor last touched a will
//!   in the current ledger. A call made with `strict = true` fails with
//!   [`WillError::MevSuspected`] if a different actor already touched the
//!   same will in this ledger, which is the signature of front-running and
//!   sandwiching. Without `strict`, the result is reported but not enforced.

use soroban_sdk::{contracttype, Address, Env};

use crate::errors::WillError;

/// Basis-point scale (100 %).
pub const BPS_SCALE: i128 = 10_000;

#[contracttype]
#[derive(Clone)]
enum MevKey {
    /// `(will_id)` -> last touch in the current ledger.
    LastTouch(u64),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
struct Touch {
    ledger: u32,
    actor: Address,
}

/// Fails if `actual` is below `expected` by more than `max_slippage_bps`.
///
/// # Errors
/// [`WillError::SlippageExceeded`]; [`WillError::ZeroAmount`] for a
/// non-positive `expected`.
pub fn check_slippage(
    expected: i128,
    actual: i128,
    max_slippage_bps: u32,
) -> Result<(), WillError> {
    if expected <= 0 {
        return Err(WillError::ZeroAmount);
    }
    let bps = i128::from(max_slippage_bps.min(10_000));
    // floor = expected * (1 - bps / 10_000), rounded up so the bound is never
    // looser than requested.
    let reduction = expected
        .checked_mul(bps)
        .ok_or(WillError::SlippageExceeded)?
        / BPS_SCALE;
    let floor = expected - reduction;
    if actual < floor {
        Err(WillError::SlippageExceeded)
    } else {
        Ok(())
    }
}

/// Fails with [`WillError::SlippageExceeded`] if `actual < min_out`.
pub fn check_min_out(actual: i128, min_out: i128) -> Result<(), WillError> {
    if actual < min_out {
        Err(WillError::SlippageExceeded)
    } else {
        Ok(())
    }
}

/// Fails with [`WillError::TxExpired`] once the ledger time reaches
/// `deadline`. A deadline of 0 means "no deadline".
pub fn check_deadline(env: &Env, deadline: u64) -> Result<(), WillError> {
    if deadline != 0 && env.ledger().timestamp() >= deadline {
        Err(WillError::TxExpired)
    } else {
        Ok(())
    }
}

/// Records that `actor` touched `will_id` in this ledger and reports whether
/// a different actor touched it earlier in the same ledger. With `strict`,
/// that case fails with [`WillError::MevSuspected`] and nothing is recorded.
pub fn observe(env: &Env, will_id: u64, actor: &Address, strict: bool) -> Result<bool, WillError> {
    let ledger = env.ledger().sequence();
    let key = MevKey::LastTouch(will_id);
    let suspected = env
        .storage()
        .temporary()
        .get::<_, Touch>(&key)
        .is_some_and(|t| t.ledger == ledger && &t.actor != actor);
    if suspected && strict {
        return Err(WillError::MevSuspected);
    }
    env.storage().temporary().set(
        &key,
        &Touch {
            ledger,
            actor: actor.clone(),
        },
    );
    env.storage().temporary().extend_ttl(&key, 2, 2);
    Ok(suspected)
}
