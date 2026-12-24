//! Persistent will snapshots with verified restore (#863).
//!
//! [`crate::contract_snapshot::Snapshot`] (#926) defines a checksummed,
//! in-memory copy of a [`Will`] but deliberately does not persist it. This
//! module adds the storage layer:
//!
//! - [`create`] stores a copy of the will, its checksum, the ledger time and
//!   sequence under a per-will snapshot id (ids start at 1 and never repeat);
//! - at most [`MAX_SNAPSHOTS`] are kept per will, and the oldest is evicted
//!   first, so the footprint stays bounded;
//! - [`restore`] recomputes the checksum before handing the will back, and
//!   returns [`WillError::InvalidSnapshot`] for a corrupted entry. It refuses
//!   to restore a snapshot onto a different will id.
//!
//! The caller decides what to do with the restored value (usually
//! `storage::save_will` after its own authorization and status checks), so
//! this module never writes a will itself.

use soroban_sdk::{contracttype, BytesN, Env, Vec};

use crate::contract_snapshot::checksum_of;
use crate::errors::WillError;
use crate::types::Will;

/// Maximum snapshots retained per will.
pub const MAX_SNAPSHOTS: u32 = 5;

/// TTL bump (in ledgers) applied to snapshot entries on write: about 30 days.
const SNAPSHOT_TTL_THRESHOLD: u32 = 17_280 * 7;
const SNAPSHOT_TTL_EXTEND_TO: u32 = 17_280 * 30;

#[contracttype]
#[derive(Clone)]
enum SnapshotKey {
    /// `(will_id)` -> retained snapshot ids, oldest first.
    Index(u64),
    /// `(will_id)` -> last id handed out.
    NextId(u64),
    /// `(will_id, snapshot_id)` -> the stored snapshot.
    Entry(u64, u32),
}

/// A persisted snapshot.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSnapshot {
    pub snapshot_id: u32,
    pub will: Will,
    /// `sha256` of the will's XDR at capture time.
    pub checksum: BytesN<32>,
    /// Ledger timestamp when the snapshot was taken.
    pub taken_at: u64,
    /// Ledger sequence when the snapshot was taken.
    pub ledger: u32,
}

fn index(env: &Env, will_id: u64) -> Vec<u32> {
    env.storage()
        .persistent()
        .get(&SnapshotKey::Index(will_id))
        .unwrap_or_else(|| Vec::new(env))
}

fn bump(env: &Env, key: &SnapshotKey) {
    env.storage()
        .persistent()
        .extend_ttl(key, SNAPSHOT_TTL_THRESHOLD, SNAPSHOT_TTL_EXTEND_TO);
}

/// Stores a snapshot of `will` and returns its id. Evicts the oldest
/// snapshot once [`MAX_SNAPSHOTS`] are held.
pub fn create(env: &Env, will: &Will) -> u32 {
    let next_key = SnapshotKey::NextId(will.id);
    let snapshot_id: u32 = env
        .storage()
        .persistent()
        .get::<_, u32>(&next_key)
        .unwrap_or(0)
        .saturating_add(1);

    let mut ids = index(env, will.id);
    while ids.len() >= MAX_SNAPSHOTS {
        let oldest = ids.pop_front_unchecked();
        env.storage()
            .persistent()
            .remove(&SnapshotKey::Entry(will.id, oldest));
    }

    let entry_key = SnapshotKey::Entry(will.id, snapshot_id);
    env.storage().persistent().set(
        &entry_key,
        &StoredSnapshot {
            snapshot_id,
            will: will.clone(),
            checksum: checksum_of(env, will),
            taken_at: env.ledger().timestamp(),
            ledger: env.ledger().sequence(),
        },
    );
    ids.push_back(snapshot_id);

    let index_key = SnapshotKey::Index(will.id);
    env.storage().persistent().set(&index_key, &ids);
    env.storage().persistent().set(&next_key, &snapshot_id);
    bump(env, &entry_key);
    bump(env, &index_key);
    bump(env, &next_key);
    snapshot_id
}

/// The stored snapshot, if it is still retained.
pub fn get(env: &Env, will_id: u64, snapshot_id: u32) -> Option<StoredSnapshot> {
    env.storage()
        .persistent()
        .get(&SnapshotKey::Entry(will_id, snapshot_id))
}

/// Retained snapshot ids for `will_id`, oldest first.
pub fn list(env: &Env, will_id: u64) -> Vec<u32> {
    index(env, will_id)
}

/// Returns the snapshotted will after verifying its checksum.
///
/// # Errors
/// - [`WillError::SnapshotNotFound`] if the id is not retained.
/// - [`WillError::InvalidSnapshot`] if the stored will no longer matches its
///   checksum or belongs to a different will id.
pub fn restore(env: &Env, will_id: u64, snapshot_id: u32) -> Result<Will, WillError> {
    let stored = get(env, will_id, snapshot_id).ok_or(WillError::SnapshotNotFound)?;
    if stored.will.id != will_id || checksum_of(env, &stored.will) != stored.checksum {
        return Err(WillError::InvalidSnapshot);
    }
    Ok(stored.will)
}

/// Deletes one snapshot. Returns `false` if it was not retained.
pub fn delete(env: &Env, will_id: u64, snapshot_id: u32) -> bool {
    let mut ids = index(env, will_id);
    let Some(position) = ids.first_index_of(snapshot_id) else {
        return false;
    };
    ids.remove(position);
    env.storage()
        .persistent()
        .remove(&SnapshotKey::Entry(will_id, snapshot_id));
    env.storage()
        .persistent()
        .set(&SnapshotKey::Index(will_id), &ids);
    true
}

/// Storage key of a snapshot entry, for tests that corrupt one on purpose.
#[cfg(test)]
pub(crate) fn test_entry_key(
    will_id: u64,
    snapshot_id: u32,
) -> impl soroban_sdk::IntoVal<Env, soroban_sdk::Val> {
    SnapshotKey::Entry(will_id, snapshot_id)
}
