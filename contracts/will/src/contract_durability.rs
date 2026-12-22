//! Durable snapshots for disaster recovery (#956).
//!
//! Persistent storage entries already survive across invocations/ledgers as
//! long as their TTL is kept bumped (see `storage.rs`'s `LIFETIME_THRESHOLD`
//! machinery for the live will record itself). This module adds an
//! explicit, separately-keyed durable copy of a will's data that a caller
//! can snapshot before a risky sequence of operations, and recover from if
//! something downstream corrupts or loses the live record.

use soroban_sdk::Env;

use crate::errors::WillError;
use crate::storage;
use crate::types::Will;

/// Private storage key for a will's durable recovery snapshot.
#[soroban_sdk::contracttype]
enum DurabilityKey {
    Snapshot(u64),
}

/// Persists a durable copy of `will_id`'s current state. Call before a
/// sequence of operations whose failure you want to be recoverable from.
pub fn persist_snapshot(env: &Env, will_id: u64) -> Result<(), WillError> {
    let will = storage::load_will(env, will_id)?;
    env.storage()
        .persistent()
        .set(&DurabilityKey::Snapshot(will_id), &will);
    Ok(())
}

/// `true` iff a durable snapshot exists for `will_id`.
pub fn has_snapshot(env: &Env, will_id: u64) -> bool {
    env.storage()
        .persistent()
        .has(&DurabilityKey::Snapshot(will_id))
}

/// Returns the durably persisted snapshot for `will_id` without touching
/// the live will record, so callers can inspect it (e.g. to decide whether
/// recovery is actually needed) before committing to a restore.
pub fn read_snapshot(env: &Env, will_id: u64) -> Result<Will, WillError> {
    env.storage()
        .persistent()
        .get(&DurabilityKey::Snapshot(will_id))
        .ok_or(WillError::NoDurableSnapshot)
}

/// Recovers `will_id` by overwriting its live record with the durable
/// snapshot taken earlier via [`persist_snapshot`]. Fails with
/// [`WillError::NoDurableSnapshot`] if no snapshot was ever taken.
pub fn recover_from_snapshot(env: &Env, will_id: u64) -> Result<Will, WillError> {
    let snapshot = read_snapshot(env, will_id)?;
    storage::save_will(env, &snapshot);
    Ok(snapshot)
}

/// Discards the durable snapshot for `will_id`, e.g. once a risky operation
/// sequence has completed successfully and the recovery point is no longer
/// needed.
pub fn clear_snapshot(env: &Env, will_id: u64) {
    env.storage()
        .persistent()
        .remove(&DurabilityKey::Snapshot(will_id));
}
