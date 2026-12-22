//! Contract state checkpointing (#959).
//!
//! Unlike [`crate::contract_recovery`]'s single "undo" slot (#958), a will
//! may accumulate up to [`MAX_CHECKPOINTS`] indexed checkpoints, each a full
//! snapshot of the will's state at the moment it was taken. Any retained
//! checkpoint can be restored later, in any order, which supports workflows
//! like "try an update, and if it's wrong, roll back to checkpoint 2"
//! without losing the other saved checkpoints.

use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::errors::WillError;
use crate::storage;
use crate::types::Will;

/// Maximum number of checkpoints retained per will. Bounds the storage
/// footprint of the checkpoint index and the cost of listing it.
pub const MAX_CHECKPOINTS: u32 = 8;

#[contracttype]
#[derive(Clone)]
enum CheckpointKey {
    /// `(will_id)` -> list of checkpoint indices currently stored, oldest
    /// first.
    Index(u64),
    /// `(will_id, checkpoint_index)` -> the snapshot taken at that index.
    Snapshot(u64, u32),
    /// `(will_id)` -> the next checkpoint index to allocate for that will.
    NextIndex(u64),
}

/// Creates a new checkpoint of `will_id`'s current state and returns the
/// index it was stored under.
///
/// If the will already holds [`MAX_CHECKPOINTS`] checkpoints, the oldest one
/// is pruned to make room (storage management), so this never fails due to
/// capacity. Only the will's owner may create a checkpoint.
pub fn create_checkpoint(env: &Env, will_id: u64, owner: &Address) -> Result<u32, WillError> {
    owner.require_auth();
    let will = storage::load_will(env, will_id)?;
    if &will.owner != owner {
        return Err(WillError::NotOwner);
    }

    let mut index_list: Vec<u32> = env
        .storage()
        .persistent()
        .get(&CheckpointKey::Index(will_id))
        .unwrap_or_else(|| Vec::new(env));

    if index_list.len() >= MAX_CHECKPOINTS {
        // Prune the oldest checkpoint to stay within the cap.
        let oldest = index_list.get(0).expect("non-empty");
        env.storage()
            .persistent()
            .remove(&CheckpointKey::Snapshot(will_id, oldest));
        index_list.remove(0);
    }

    let next_index: u32 = env
        .storage()
        .persistent()
        .get(&CheckpointKey::NextIndex(will_id))
        .unwrap_or(0);

    env.storage()
        .persistent()
        .set(&CheckpointKey::Snapshot(will_id, next_index), &will);
    index_list.push_back(next_index);
    env.storage()
        .persistent()
        .set(&CheckpointKey::Index(will_id), &index_list);
    env.storage()
        .persistent()
        .set(&CheckpointKey::NextIndex(will_id), &(next_index + 1));

    Ok(next_index)
}

/// Restores `will_id` to the state stored at `checkpoint_index`.
///
/// Returns [`WillError::CheckpointNotFound`] if no checkpoint exists at that
/// index (including one already pruned by capacity management). The
/// checkpoint itself is left in place, so it can be restored again. Only the
/// will's owner may restore a checkpoint.
pub fn restore_checkpoint(
    env: &Env,
    will_id: u64,
    checkpoint_index: u32,
    owner: &Address,
) -> Result<(), WillError> {
    owner.require_auth();
    let current = storage::load_will(env, will_id)?;
    if &current.owner != owner {
        return Err(WillError::NotOwner);
    }

    let snapshot: Will = env
        .storage()
        .persistent()
        .get(&CheckpointKey::Snapshot(will_id, checkpoint_index))
        .ok_or(WillError::CheckpointNotFound)?;

    storage::save_will(env, &snapshot);
    Ok(())
}

/// Returns the indices of every checkpoint currently retained for
/// `will_id`, oldest first.
pub fn list_checkpoints(env: &Env, will_id: u64) -> Vec<u32> {
    env.storage()
        .persistent()
        .get(&CheckpointKey::Index(will_id))
        .unwrap_or_else(|| Vec::new(env))
}
