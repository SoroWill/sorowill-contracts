//! Contract failure recovery (#958).
//!
//! Gives the will's owner a way to snapshot a will's full state and restore
//! it later if a subsequent operation leaves the will in an unexpected or
//! undesired state. This is deliberately independent of
//! [`crate::contract_checkpoint`] (#959): a recovery point is a single,
//! owner-triggered "undo" slot meant for failure recovery, while a
//! checkpoint is one of several retained, indexed snapshots meant for
//! point-in-time restoration. They happen to share the same underlying
//! snapshot shape but serve different callers and lifecycles.

use soroban_sdk::{contracttype, Address, Env};

use crate::errors::WillError;
use crate::storage;
use crate::types::Will;

#[contracttype]
#[derive(Clone)]
enum RecoveryKey {
    /// `(will_id)` -> the most recently saved recovery point for that will.
    Point(u64),
}

#[contracttype]
#[derive(Clone)]
struct RecoveryPoint {
    will: Will,
    /// The schema version the will carried when the snapshot was taken, used
    /// by [`recover_will`]'s verification check to detect a snapshot that
    /// predates a schema migration and would be unsafe to restore verbatim.
    schema_version: u32,
}

/// Creates (or overwrites) a recovery point for `will_id` with the will's
/// current on-chain state. Only the will's owner may create one.
pub fn create_recovery_point(env: &Env, will_id: u64, owner: &Address) -> Result<(), WillError> {
    owner.require_auth();
    let will = storage::load_will(env, will_id)?;
    if &will.owner != owner {
        return Err(WillError::NotOwner);
    }

    let point = RecoveryPoint {
        schema_version: will.schema_version,
        will,
    };
    env.storage()
        .persistent()
        .set(&RecoveryKey::Point(will_id), &point);
    Ok(())
}

/// Returns `true` if a recovery point exists for `will_id`.
pub fn has_recovery_point(env: &Env, will_id: u64) -> bool {
    env.storage()
        .persistent()
        .has(&RecoveryKey::Point(will_id))
}

/// Restores `will_id` to the state captured by its most recent recovery
/// point, created via [`create_recovery_point`].
///
/// # Verification
///
/// Before restoring, this checks that the recovery point's `schema_version`
/// still matches the will's *current* `schema_version`. If the live will has
/// since been migrated to a newer schema, restoring the older snapshot
/// verbatim could silently downgrade it, so the restore is rejected with
/// [`WillError::RecoveryVerificationFailed`] instead.
///
/// Returns [`WillError::NoRecoveryPoint`] if no recovery point exists for
/// `will_id`. Only the will's owner may trigger a restore.
pub fn recover_will(env: &Env, will_id: u64, owner: &Address) -> Result<(), WillError> {
    owner.require_auth();
    let current = storage::load_will(env, will_id)?;
    if &current.owner != owner {
        return Err(WillError::NotOwner);
    }

    let point: RecoveryPoint = env
        .storage()
        .persistent()
        .get(&RecoveryKey::Point(will_id))
        .ok_or(WillError::NoRecoveryPoint)?;

    if point.schema_version != current.schema_version {
        return Err(WillError::RecoveryVerificationFailed);
    }

    storage::save_will(env, &point.will);
    Ok(())
}

/// Removes the recovery point for `will_id`, if any.
pub fn clear_recovery_point(env: &Env, will_id: u64) {
    env.storage()
        .persistent()
        .remove(&RecoveryKey::Point(will_id));
}
