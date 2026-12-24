//! Sybil resistance for permissionless entrypoints (#865).
//!
//! Three independent checks, each cheap enough to run at the top of an
//! entrypoint:
//!
//! - **Identity verification.** Verifiers, registered by the admin flow,
//!   attest that an address is a verified identity until an expiry time.
//!   [`require_verified`] fails with [`WillError::IdentityNotVerified`] for
//!   addresses without a live attestation.
//! - **Rate limiting.** [`check_rate`] allows at most `max_actions` calls per
//!   address and action within a fixed window, then fails with
//!   [`WillError::RateLimited`] until the window rolls over. Counters live in
//!   temporary storage, so they expire on their own.
//! - **Anti-spam deposit.** [`require_min_deposit`] makes each new will
//!   lock a minimum amount, so creating many throwaway wills costs real
//!   funds ([`WillError::DepositTooSmall`]).

use soroban_sdk::{contracttype, Address, Env, Symbol, Vec};

use crate::errors::WillError;

#[contracttype]
#[derive(Clone)]
enum SybilKey {
    /// Addresses allowed to attest identities.
    Verifiers,
    /// `(subject)` -> attestation.
    Verified(Address),
    /// `(address, action, window_start)` -> calls in that window.
    Rate(Address, Symbol, u64),
}

/// A verifier's attestation that `subject` is a verified identity.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attestation {
    pub verifier: Address,
    pub verified_at: u64,
    pub expires_at: u64,
}

fn verifiers(env: &Env) -> Vec<Address> {
    env.storage()
        .instance()
        .get(&SybilKey::Verifiers)
        .unwrap_or_else(|| Vec::new(env))
}

/// Registers a verifier. The calling entrypoint must already have checked
/// that the caller is the admin.
pub fn add_verifier(env: &Env, verifier: &Address) {
    let mut list = verifiers(env);
    if !list.contains(verifier) {
        list.push_back(verifier.clone());
        env.storage().instance().set(&SybilKey::Verifiers, &list);
    }
}

/// Removes a verifier. Its existing attestations stay valid until they
/// expire or are revoked.
pub fn remove_verifier(env: &Env, verifier: &Address) {
    let mut list = verifiers(env);
    if let Some(i) = list.first_index_of(verifier) {
        list.remove(i);
        env.storage().instance().set(&SybilKey::Verifiers, &list);
    }
}

/// Records that `subject` is verified until `expires_at`. `verifier` must
/// authorize and be registered.
pub fn attest(
    env: &Env,
    verifier: &Address,
    subject: &Address,
    expires_at: u64,
) -> Result<(), WillError> {
    verifier.require_auth();
    if !verifiers(env).contains(verifier) {
        return Err(WillError::NotAdmin);
    }
    let now = env.ledger().timestamp();
    if expires_at <= now {
        return Err(WillError::TxExpired);
    }
    env.storage().persistent().set(
        &SybilKey::Verified(subject.clone()),
        &Attestation {
            verifier: verifier.clone(),
            verified_at: now,
            expires_at,
        },
    );
    Ok(())
}

/// Revokes `subject`'s attestation.
pub fn revoke(env: &Env, subject: &Address) {
    env.storage()
        .persistent()
        .remove(&SybilKey::Verified(subject.clone()));
}

/// Whether `subject` holds an unexpired attestation.
pub fn is_verified(env: &Env, subject: &Address) -> bool {
    env.storage()
        .persistent()
        .get::<_, Attestation>(&SybilKey::Verified(subject.clone()))
        .is_some_and(|a| env.ledger().timestamp() < a.expires_at)
}

/// Fails with [`WillError::IdentityNotVerified`] unless `subject` is verified.
pub fn require_verified(env: &Env, subject: &Address) -> Result<(), WillError> {
    if is_verified(env, subject) {
        Ok(())
    } else {
        Err(WillError::IdentityNotVerified)
    }
}

/// Counts one `action` by `caller` in the current fixed window of
/// `window_seconds`, failing with [`WillError::RateLimited`] once
/// `max_actions` calls have been made in that window. A rejected call is not
/// counted.
pub fn check_rate(
    env: &Env,
    caller: &Address,
    action: Symbol,
    max_actions: u32,
    window_seconds: u64,
) -> Result<u32, WillError> {
    let window = window_seconds.max(1);
    let now = env.ledger().timestamp();
    let window_start = now - now % window;
    let key = SybilKey::Rate(caller.clone(), action, window_start);
    let used: u32 = env.storage().temporary().get(&key).unwrap_or(0);
    if used >= max_actions {
        return Err(WillError::RateLimited);
    }
    let used = used + 1;
    env.storage().temporary().set(&key, &used);
    // Keep the counter for about one window (5-second ledgers).
    let ledgers = u32::try_from(window / 5 + 1).unwrap_or(u32::MAX);
    env.storage().temporary().extend_ttl(&key, ledgers, ledgers);
    Ok(used)
}

/// Fails with [`WillError::DepositTooSmall`] if `amount` is below `minimum`.
pub fn require_min_deposit(amount: i128, minimum: i128) -> Result<(), WillError> {
    if amount < minimum {
        Err(WillError::DepositTooSmall)
    } else {
        Ok(())
    }
}
