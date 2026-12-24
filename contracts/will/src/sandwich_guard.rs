//! Sandwich-attack protection (#868).
//!
//! A sandwich attack puts the attacker's transactions directly before and
//! after the victim's in the same ledger. This module protects calls that
//! move a will's value in three ways:
//!
//! - **Order protection.** Each will has a state nonce that [`bump_nonce`]
//!   advances on every state-changing call. A caller passes the nonce it read,
//!   and [`check_nonce`] rejects it with [`WillError::StaleWillState`] if
//!   anything ran in between.
//! - **Transaction ordering.** [`record_touch`] keeps the ordered list of
//!   actors that touched a will in the current ledger, and fails with
//!   [`WillError::SandwichDetected`] when an actor returns after a different
//!   actor (the A, B, A pattern).
//! - **Slippage checks.** [`check_slippage`] bounds the executed amount
//!   against the quote in basis points ([`WillError::SlippageExceeded`]).

use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::errors::WillError;

/// Most actors remembered per will per ledger.
pub const MAX_TOUCHES_PER_LEDGER: u32 = 16;

#[contracttype]
#[derive(Clone)]
enum SandwichKey {
    /// `(will_id)` -> state nonce.
    Nonce(u64),
    /// `(will_id, ledger)` -> actors in call order.
    Touches(u64, u32),
}

/// Current state nonce of `will_id` (0 before any change).
pub fn nonce(env: &Env, will_id: u64) -> u64 {
    env.storage()
        .persistent()
        .get(&SandwichKey::Nonce(will_id))
        .unwrap_or(0)
}

/// Advances the nonce; call after every state-changing operation.
pub fn bump_nonce(env: &Env, will_id: u64) -> u64 {
    let next = nonce(env, will_id).saturating_add(1);
    env.storage()
        .persistent()
        .set(&SandwichKey::Nonce(will_id), &next);
    next
}

/// Fails with [`WillError::StaleWillState`] unless `expected` is current.
pub fn check_nonce(env: &Env, will_id: u64, expected: u64) -> Result<(), WillError> {
    if nonce(env, will_id) == expected {
        Ok(())
    } else {
        Err(WillError::StaleWillState)
    }
}

/// Appends `actor` to this ledger's touch list for `will_id`.
///
/// # Errors
/// [`WillError::SandwichDetected`] if `actor` already touched the will in
/// this ledger and a different actor came after it. The touch is not
/// recorded in that case.
pub fn record_touch(env: &Env, will_id: u64, actor: &Address) -> Result<(), WillError> {
    let key = SandwichKey::Touches(will_id, env.ledger().sequence());
    let mut touches: Vec<Address> = env
        .storage()
        .temporary()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    if let Some(first) = touches.first_index_of(actor) {
        let someone_else_after = touches.iter().skip(first as usize + 1).any(|a| &a != actor);
        if someone_else_after {
            return Err(WillError::SandwichDetected);
        }
    }
    if touches.len() < MAX_TOUCHES_PER_LEDGER {
        touches.push_back(actor.clone());
        env.storage().temporary().set(&key, &touches);
        env.storage().temporary().extend_ttl(&key, 2, 2);
    }
    Ok(())
}

/// Fails if `actual` is below `quoted` by more than `max_bps` basis points.
pub fn check_slippage(quoted: i128, actual: i128, max_bps: u32) -> Result<(), WillError> {
    if quoted <= 0 {
        return Err(WillError::ZeroAmount);
    }
    let reduction = quoted
        .checked_mul(i128::from(max_bps.min(10_000)))
        .ok_or(WillError::SlippageExceeded)?
        / 10_000;
    if actual < quoted - reduction {
        Err(WillError::SlippageExceeded)
    } else {
        Ok(())
    }
}
