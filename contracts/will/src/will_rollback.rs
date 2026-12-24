//! Rollback of beneficiary changes (issue #920).
//!
//! The owner records a snapshot of the will's beneficiary list with
//! `vr_snapshot`; a later `vr_rollback` restores the most recent snapshot.
//! History is bounded to [`VR_SNAPSHOT_CAP`] snapshots. Rollback is only
//! allowed while the will is `PendingConfirmation` or `Active`, and the
//! snapshot is re-validated before it is applied.
//!
//! Scope: only `Will.beneficiaries` is snapshotted. Balances, guardians and
//! status are never rolled back, so executed or distributed state is never
//! reverted. Snapshots are explicit (not taken automatically by existing
//! entrypoints).

use soroban_sdk::{contractimpl, contracttype, panic_with_error, symbol_short, Address, Env, Vec};

use crate::will_access::{load, require_role, VrError, VrKey};
use crate::{
    storage, Allocation, Beneficiary, WillContract, WillContractArgs, WillContractClient,
    WillStatus,
};

/// Maximum snapshots retained per will.
pub const VR_SNAPSHOT_CAP: u32 = 5;

/// A recorded beneficiary list.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VrSnapshot {
    /// Ledger timestamp when the snapshot was taken.
    pub taken_at: u64,
    /// Beneficiaries at that time.
    pub beneficiaries: Vec<Beneficiary>,
}

fn snapshots(env: &Env, will_id: u64) -> Vec<VrSnapshot> {
    env.storage()
        .persistent()
        .get(&VrKey::Snaps(will_id))
        .unwrap_or(Vec::new(env))
}

fn is_editable(status: WillStatus) -> bool {
    matches!(status, WillStatus::PendingConfirmation | WillStatus::Active)
}

/// Consistency check applied to a snapshot before it is restored: non-empty,
/// no duplicate addresses, positive allocations, and percentage entries sum to
/// 10_000 bps when no fixed-amount entries are present.
fn is_consistent(list: &Vec<Beneficiary>) -> bool {
    if list.is_empty() {
        return false;
    }
    let mut pct: u32 = 0;
    let mut has_fixed = false;
    for i in 0..list.len() {
        let b = list.get(i).unwrap();
        for j in 0..i {
            if list.get(j).unwrap().address == b.address {
                return false;
            }
        }
        match b.allocation {
            Allocation::Percentage(bp) => {
                if bp == 0 {
                    return false;
                }
                pct = pct.saturating_add(bp);
            }
            Allocation::FixedAmount(amount) => {
                if amount <= 0 {
                    return false;
                }
                has_fixed = true;
            }
        }
    }
    has_fixed || pct == 10_000
}

#[contractimpl]
impl WillContract {
    /// Records the current beneficiary list. Owner only; editable wills only.
    pub fn vr_snapshot(env: Env, will_id: u64, caller: Address) {
        let will = load(&env, will_id);
        require_role(&env, &will, &caller, &[]);
        if !is_editable(will.status) {
            panic_with_error!(&env, VrError::NotEditable);
        }
        let mut list = snapshots(&env, will_id);
        if list.len() >= VR_SNAPSHOT_CAP {
            list.pop_front();
        }
        list.push_back(VrSnapshot {
            taken_at: env.ledger().timestamp(),
            beneficiaries: will.beneficiaries.clone(),
        });
        env.storage()
            .persistent()
            .set(&VrKey::Snaps(will_id), &list);
        crate::will_audit::record(&env, will_id, &caller, symbol_short!("snapshot"));
    }

    /// Number of snapshots currently held for `will_id`.
    pub fn vr_snapshot_count(env: Env, will_id: u64) -> u32 {
        snapshots(&env, will_id).len()
    }

    /// Returns the snapshot history, oldest first.
    pub fn vr_snapshot_history(env: Env, will_id: u64) -> Vec<VrSnapshot> {
        snapshots(&env, will_id)
    }

    /// Restores the most recent snapshot and removes it from history.
    /// Owner only; editable wills only; snapshot must pass consistency checks.
    #[allow(deprecated)]
    pub fn vr_rollback(env: Env, will_id: u64, caller: Address) {
        let mut will = load(&env, will_id);
        require_role(&env, &will, &caller, &[]);
        if !is_editable(will.status) || will.triggered_beneficiaries.is_some() {
            panic_with_error!(&env, VrError::NotEditable);
        }
        let mut list = snapshots(&env, will_id);
        let snap = match list.pop_back() {
            Some(s) => s,
            None => panic_with_error!(&env, VrError::NothingToRollback),
        };
        if !is_consistent(&snap.beneficiaries) {
            panic_with_error!(&env, VrError::InconsistentSnapshot);
        }
        will.beneficiaries = snap.beneficiaries;
        storage::save_will(&env, &will);
        env.storage()
            .persistent()
            .set(&VrKey::Snaps(will_id), &list);
        env.events()
            .publish((symbol_short!("vr_rollbk"), will_id), snap.taken_at);
        crate::will_audit::record(&env, will_id, &caller, symbol_short!("rollback"));
    }
}
