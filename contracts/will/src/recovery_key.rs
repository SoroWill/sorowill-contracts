//! Recovery key for a will owner who lost their key (#875).
//!
//! - **Key generation.** The owner generates a 32-byte secret off-chain, or
//!   with [`generate_secret`] from the host PRNG in a simulation, and keeps
//!   it offline.
//! - **Secure storage.** Only `sha256(will_id_be_bytes || secret)`
//!   is stored, through [`set_recovery_key`]. The secret itself never
//!   touches the ledger until it is used.
//! - **Recovery process.** [`start_recovery`] reveals the secret and names
//!   the new owner. After [`RECOVERY_DELAY_SECONDS`],
//!   [`complete_recovery`] returns the new owner for the caller to write into
//!   the will. During the delay, the current owner can [`cancel_recovery`]
//!   (for example, if the secret leaked). A completed recovery deletes the
//!   key, so a revealed secret cannot be reused.

use soroban_sdk::{contracttype, Address, Bytes, BytesN, Env};

use crate::errors::WillError;

/// Time the current owner has to cancel a recovery: 7 days.
pub const RECOVERY_DELAY_SECONDS: u64 = 7 * 24 * 60 * 60;

#[contracttype]
#[derive(Clone)]
enum RecoveryKey {
    /// `(will_id)` -> commitment to the secret.
    Commitment(u64),
    /// `(will_id)` -> recovery in progress.
    Pending(u64),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingRecovery {
    pub new_owner: Address,
    pub started_at: u64,
    pub ready_at: u64,
}

/// Commitment for `secret` on `will_id`.
pub fn commitment(env: &Env, will_id: u64, secret: &BytesN<32>) -> BytesN<32> {
    let mut data = Bytes::from_array(env, &will_id.to_be_bytes());
    data.append(&Bytes::from(secret.clone()));
    env.crypto().sha256(&data).into()
}

/// A random 32-byte secret from the host PRNG (for tests and simulations;
/// production owners should generate it off-chain).
pub fn generate_secret(env: &Env) -> BytesN<32> {
    env.prng().gen()
}

/// Stores (or replaces) the will's recovery commitment. `owner` must
/// authorize; the entrypoint checks that it owns the will. Any pending
/// recovery is cancelled.
pub fn set_recovery_key(env: &Env, will_id: u64, owner: &Address, commitment: BytesN<32>) {
    owner.require_auth();
    env.storage()
        .persistent()
        .set(&RecoveryKey::Commitment(will_id), &commitment);
    env.storage()
        .persistent()
        .remove(&RecoveryKey::Pending(will_id));
}

/// Whether the will has a recovery key.
pub fn has_recovery_key(env: &Env, will_id: u64) -> bool {
    env.storage()
        .persistent()
        .has(&RecoveryKey::Commitment(will_id))
}

/// Starts a recovery by revealing `secret`. `new_owner` must authorize.
///
/// # Errors
/// [`WillError::RecoveryKeyNotSet`] or [`WillError::InvalidRecoveryKey`].
pub fn start_recovery(
    env: &Env,
    will_id: u64,
    new_owner: &Address,
    secret: &BytesN<32>,
) -> Result<PendingRecovery, WillError> {
    new_owner.require_auth();
    let stored: BytesN<32> = env
        .storage()
        .persistent()
        .get(&RecoveryKey::Commitment(will_id))
        .ok_or(WillError::RecoveryKeyNotSet)?;
    if commitment(env, will_id, secret) != stored {
        return Err(WillError::InvalidRecoveryKey);
    }
    let now = env.ledger().timestamp();
    let pending = PendingRecovery {
        new_owner: new_owner.clone(),
        started_at: now,
        ready_at: now.saturating_add(RECOVERY_DELAY_SECONDS),
    };
    env.storage()
        .persistent()
        .set(&RecoveryKey::Pending(will_id), &pending);
    Ok(pending)
}

/// The recovery in progress, if any.
pub fn pending(env: &Env, will_id: u64) -> Option<PendingRecovery> {
    env.storage()
        .persistent()
        .get(&RecoveryKey::Pending(will_id))
}

/// Cancels a pending recovery. `owner` must authorize (the entrypoint
/// checks ownership).
pub fn cancel_recovery(env: &Env, will_id: u64, owner: &Address) {
    owner.require_auth();
    env.storage()
        .persistent()
        .remove(&RecoveryKey::Pending(will_id));
}

/// Completes the recovery after the delay and returns the new owner. The
/// key and the pending entry are deleted.
///
/// # Errors
/// [`WillError::RecoveryKeyNotSet`] with no recovery in progress;
/// [`WillError::RecoveryNotReady`] before `ready_at`.
pub fn complete_recovery(env: &Env, will_id: u64) -> Result<Address, WillError> {
    let p = pending(env, will_id).ok_or(WillError::RecoveryKeyNotSet)?;
    if env.ledger().timestamp() < p.ready_at {
        return Err(WillError::RecoveryNotReady);
    }
    env.storage()
        .persistent()
        .remove(&RecoveryKey::Pending(will_id));
    env.storage()
        .persistent()
        .remove(&RecoveryKey::Commitment(will_id));
    Ok(p.new_owner)
}
