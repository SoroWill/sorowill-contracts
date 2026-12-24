//! Contract quota management (#963).
//!
//! A *quota* bounds how many wills a single owner may create. The limit is
//! configured by the admin (see [`set_quota`]) and defaults to
//! [`DEFAULT_QUOTA`] when unset. Usage is tracked per owner in persistent
//! storage and enforced by [`enforce`] before any token transfer happens, so a
//! rejected `create_will` never locks funds.
//!
//! Usage is incremented by [`record_usage`] once a will has actually been
//! created, and decremented by [`release_usage`] when a will reaches a
//! terminal state (`Released` / `Cancelled`) so the owner can create a
//! replacement will.

use soroban_sdk::{contracttype, panic_with_error, Address, Env};

use crate::access;
use crate::errors::WillError;

/// Default per-owner will quota when the admin has not configured one.
pub const DEFAULT_QUOTA: u32 = 100;

#[contracttype]
#[derive(Clone)]
enum QuotaKey {
    /// Admin-configured per-owner will quota.
    Limit,
    /// Number of wills currently counted against an owner's quota.
    Usage(Address),
}

/// Returns the configured per-owner quota, or [`DEFAULT_QUOTA`] if unset.
pub fn quota(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&QuotaKey::Limit)
        .unwrap_or(DEFAULT_QUOTA)
}

/// Sets the per-owner will quota. Admin only.
pub fn set_quota(env: &Env, limit: u32) {
    access::require_admin(env);
    env.storage().instance().set(&QuotaKey::Limit, &limit);
}

/// Returns the number of wills currently counted against `owner`'s quota.
pub fn usage(env: &Env, owner: &Address) -> u32 {
    env.storage()
        .persistent()
        .get(&QuotaKey::Usage(owner.clone()))
        .unwrap_or(0)
}

/// Panics with [`WillError::QuotaExceeded`] if `owner` has already reached the
/// configured quota. Call before any token transfer.
pub fn enforce(env: &Env, owner: &Address) {
    if usage(env, owner) >= quota(env) {
        panic_with_error!(env, WillError::QuotaExceeded);
    }
}

/// Records one additional will against `owner`'s quota.
pub fn record_usage(env: &Env, owner: &Address) {
    let next = usage(env, owner).saturating_add(1);
    env.storage()
        .persistent()
        .set(&QuotaKey::Usage(owner.clone()), &next);
}

/// Releases one will from `owner`'s quota (e.g. on release or cancellation).
pub fn release_usage(env: &Env, owner: &Address) {
    let current = usage(env, owner);
    if current == 0 {
        return;
    }
    env.storage()
        .persistent()
        .set(&QuotaKey::Usage(owner.clone()), &(current - 1));
}
