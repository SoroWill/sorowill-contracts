//! Checksum-based integrity verification for a stored [`Will`] (#954).
//!
//! Unlike `contract_consistency.rs` (which checks a will's fields against
//! each other), this module detects corruption by comparing a will's
//! current XDR-encoded bytes against a checksum captured earlier — the same
//! sha256-of-XDR technique `contract_snapshot.rs` (#926) uses for its
//! snapshots, applied here as a lightweight tamper/corruption detector
//! instead of a restorable snapshot.

use soroban_sdk::{xdr::ToXdr, Bytes, Env};

use crate::errors::WillError;
use crate::storage;

/// Private storage key for a will's last-recorded integrity checksum.
#[soroban_sdk::contracttype]
enum IntegrityKey {
    Checksum(u64),
}

fn encode(env: &Env, will_id: u64) -> Result<Bytes, WillError> {
    let will = storage::load_will(env, will_id)?;
    Ok(will.to_xdr(env))
}

fn checksum_of(env: &Env, bytes: &Bytes) -> Bytes {
    let digest = env.crypto().sha256(bytes);
    Bytes::from_array(env, &digest.to_array())
}

/// Computes and stores `will_id`'s current checksum, to be compared against
/// later via [`verify_integrity`].
pub fn record_checksum(env: &Env, will_id: u64) -> Result<Bytes, WillError> {
    let bytes = encode(env, will_id)?;
    let checksum = checksum_of(env, &bytes);
    env.storage()
        .persistent()
        .set(&IntegrityKey::Checksum(will_id), &checksum);
    Ok(checksum)
}

/// Recomputes `will_id`'s checksum and compares it against the one
/// previously recorded via [`record_checksum`]. Returns `Ok(true)` if they
/// match (no corruption detected), `Ok(false)` if they differ (corruption
/// detected), and `Err` if no checksum was ever recorded or the will does
/// not exist.
pub fn verify_integrity(env: &Env, will_id: u64) -> Result<bool, WillError> {
    let recorded: Bytes = env
        .storage()
        .persistent()
        .get(&IntegrityKey::Checksum(will_id))
        .ok_or(WillError::NoDurableSnapshot)?;
    let bytes = encode(env, will_id)?;
    let current = checksum_of(env, &bytes);
    Ok(current == recorded)
}

/// Returns `Err(WillError::IntegrityCheckFailed)` if [`verify_integrity`]
/// detects corruption, `Ok(())` otherwise. A thin assertion wrapper for
/// callers that want to fail fast rather than branch on a bool.
pub fn assert_integrity(env: &Env, will_id: u64) -> Result<(), WillError> {
    if verify_integrity(env, will_id)? {
        Ok(())
    } else {
        Err(WillError::IntegrityCheckFailed)
    }
}

/// Recovery: re-records the checksum from the will's current (now assumed
/// to be correct/repaired) state, so future [`verify_integrity`] calls
/// compare against the new baseline instead of permanently flagging the
/// will as corrupt.
pub fn reset_checksum(env: &Env, will_id: u64) -> Result<Bytes, WillError> {
    record_checksum(env, will_id)
}
