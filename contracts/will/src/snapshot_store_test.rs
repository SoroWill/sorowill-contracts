#![cfg(test)]
//! Tests for persistent will snapshots (#863).

use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger},
    Address, BytesN, Env, Map, Vec,
};

use crate::errors::WillError;
use crate::snapshot_store::{self, MAX_SNAPSHOTS};
use crate::types::{Will, WillStatus};

#[contract]
struct SnapshotStoreHost;

#[contractimpl]
impl SnapshotStoreHost {}

pub(crate) fn sample_will(env: &Env, id: u64) -> Will {
    let owner = Address::generate(env);
    let token = Address::generate(env);
    let mut balances = Map::new(env);
    balances.set(token.clone(), 1_000_i128);
    Will {
        id,
        owner,
        balances,
        token,
        is_native: false,
        balance: 1_000,
        beneficiaries: Vec::new(env),
        hashed_beneficiaries: Vec::new(env),
        checkin_period_days: 90,
        grace_period_days: 7,
        last_checkin: env.ledger().timestamp(),
        trigger_time: None,
        confirmation_deadline: None,
        status: WillStatus::Active,
        guardians: Vec::new(env),
        guardian_vote_weight: 0,
        guardian_votes: 0,
        guardian_cancel_vote_weight: 0,
        guardian_cancel_votes: 0,
        guardian_threshold: 0,
        guardian_list_updated_at: 0,
        schema_version: 1,
        keeper_bounty_bps: 0,
        delegate: None,
        triggered_beneficiaries: None,
    }
}

fn host(env: &Env) -> Address {
    env.ledger().set_timestamp(1_700_000_000);
    env.register(SnapshotStoreHost, ())
}

#[test]
fn create_stores_and_restore_returns_the_captured_will() {
    let env = Env::default();
    let id = host(&env);
    env.as_contract(&id, || {
        let will = sample_will(&env, 7);
        let snapshot_id = snapshot_store::create(&env, &will);
        assert_eq!(snapshot_id, 1);

        let stored = snapshot_store::get(&env, 7, snapshot_id).unwrap();
        assert_eq!(stored.taken_at, 1_700_000_000);
        assert_eq!(stored.will, will);
        assert_eq!(snapshot_store::list(&env, 7).len(), 1);

        // The live will changes afterwards; the snapshot does not.
        let mut changed = will.clone();
        changed.balance = 1;
        assert_eq!(snapshot_store::restore(&env, 7, snapshot_id), Ok(will));
        assert_ne!(snapshot_store::restore(&env, 7, snapshot_id), Ok(changed));
    });
}

#[test]
fn restore_of_missing_snapshot_is_not_found() {
    let env = Env::default();
    let id = host(&env);
    env.as_contract(&id, || {
        assert_eq!(
            snapshot_store::restore(&env, 7, 1),
            Err(WillError::SnapshotNotFound)
        );
    });
}

#[test]
fn oldest_snapshot_is_evicted_at_the_cap_and_ids_never_repeat() {
    let env = Env::default();
    let id = host(&env);
    env.as_contract(&id, || {
        let will = sample_will(&env, 3);
        for _ in 0..MAX_SNAPSHOTS + 2 {
            snapshot_store::create(&env, &will);
        }
        let ids = snapshot_store::list(&env, 3);
        assert_eq!(ids.len(), MAX_SNAPSHOTS);
        assert_eq!(ids.first().unwrap(), 3, "ids 1 and 2 were evicted");
        assert_eq!(ids.last().unwrap(), MAX_SNAPSHOTS + 2);
        assert!(snapshot_store::get(&env, 3, 1).is_none());
        assert_eq!(
            snapshot_store::restore(&env, 3, 1),
            Err(WillError::SnapshotNotFound)
        );
    });
}

#[test]
fn tampered_snapshot_is_rejected() {
    let env = Env::default();
    let id = host(&env);
    env.as_contract(&id, || {
        let will = sample_will(&env, 9);
        let snapshot_id = snapshot_store::create(&env, &will);
        let mut stored = snapshot_store::get(&env, 9, snapshot_id).unwrap();
        stored.checksum = BytesN::from_array(&env, &[0u8; 32]);
        // Write the corrupted entry back through the same key layout.
        env.storage().persistent().set(
            &crate::snapshot_store::test_entry_key(9, snapshot_id),
            &stored,
        );
        assert_eq!(
            snapshot_store::restore(&env, 9, snapshot_id),
            Err(WillError::InvalidSnapshot)
        );
    });
}

#[test]
fn snapshots_are_scoped_per_will_and_deletable() {
    let env = Env::default();
    let id = host(&env);
    env.as_contract(&id, || {
        let a = snapshot_store::create(&env, &sample_will(&env, 1));
        snapshot_store::create(&env, &sample_will(&env, 2));
        assert_eq!(snapshot_store::list(&env, 1).len(), 1);
        assert_eq!(snapshot_store::list(&env, 2).len(), 1);

        assert!(snapshot_store::delete(&env, 1, a));
        assert!(!snapshot_store::delete(&env, 1, a));
        assert_eq!(snapshot_store::list(&env, 1).len(), 0);
        assert_eq!(snapshot_store::list(&env, 2).len(), 1);
    });
}
