//! Flash-loan guard (#869).
//!
//! A flash loan borrows, uses and repays funds inside one transaction, so the
//! borrowed funds look like a real balance for exactly one ledger. This guard
//! blocks that pattern for will deposits and withdrawals:
//!
//! - **Block flash loans.** [`on_deposit`] records the ledger of an address's
//!   latest deposit into a will. [`check_withdrawal`] rejects a withdrawal by
//!   the same address in the same ledger ([`WillError::FlashLoanBlocked`]).
//! - **Request validation.** [`check_withdrawal`] also rejects non-positive
//!   amounts ([`WillError::ZeroAmount`]) and amounts above the funds that
//!   were deposited in an earlier ledger (the "settled" balance).
//! - **Error handling.** Every rejection is a typed [`WillError`], and a
//!   rejected call changes no state.

use soroban_sdk::{contracttype, Address, Env};

use crate::errors::WillError;

#[contracttype]
#[derive(Clone)]
enum FlashKey {
    /// `(will_id, address)` -> deposit bookkeeping.
    Deposits(u64, Address),
}

#[contracttype]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DepositState {
    /// Ledger of the latest deposit.
    pub last_deposit_ledger: u32,
    /// Amount deposited in that ledger (not yet settled).
    pub pending: i128,
    /// Amount deposited in earlier ledgers, net of withdrawals.
    pub settled: i128,
}

/// Bookkeeping as of the current ledger: deposits from earlier ledgers count
/// as settled.
pub fn state(env: &Env, will_id: u64, who: &Address) -> DepositState {
    let mut s: DepositState = env
        .storage()
        .persistent()
        .get(&FlashKey::Deposits(will_id, who.clone()))
        .unwrap_or_default();
    if s.pending != 0 && s.last_deposit_ledger != env.ledger().sequence() {
        s.settled += s.pending;
        s.pending = 0;
    }
    s
}

fn save(env: &Env, will_id: u64, who: &Address, s: &DepositState) {
    env.storage()
        .persistent()
        .set(&FlashKey::Deposits(will_id, who.clone()), s);
}

/// Records a deposit of `amount` by `who` into `will_id`.
pub fn on_deposit(env: &Env, will_id: u64, who: &Address, amount: i128) -> Result<(), WillError> {
    if amount <= 0 {
        return Err(WillError::ZeroAmount);
    }
    let mut s = state(env, will_id, who);
    s.last_deposit_ledger = env.ledger().sequence();
    s.pending = s
        .pending
        .checked_add(amount)
        .ok_or(WillError::BalanceExceedsMax)?;
    save(env, will_id, who, &s);
    Ok(())
}

/// Validates a withdrawal of `amount` by `who` and books it.
///
/// # Errors
/// - [`WillError::ZeroAmount`] for `amount <= 0`.
/// - [`WillError::FlashLoanBlocked`] if `who` deposited in this ledger, or
///   `amount` exceeds the settled balance.
pub fn check_withdrawal(
    env: &Env,
    will_id: u64,
    who: &Address,
    amount: i128,
) -> Result<(), WillError> {
    if amount <= 0 {
        return Err(WillError::ZeroAmount);
    }
    let mut s = state(env, will_id, who);
    if s.pending > 0 || amount > s.settled {
        return Err(WillError::FlashLoanBlocked);
    }
    s.settled -= amount;
    save(env, will_id, who, &s);
    Ok(())
}
