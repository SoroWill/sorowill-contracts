#![cfg(test)]

//! Tests for issue #920: beneficiary rollback (`will_rollback`).

use soroban_sdk::{testutils::Address as _, vec, Address, Env};

use crate::valreb_access_test::setup;
use crate::will_rollback::VR_SNAPSHOT_CAP;
use crate::{storage, Allocation, Beneficiary, WillContractClient, WillStatus};

fn set_beneficiaries(env: &Env, id: &Address, will_id: u64, who: Address, bp: u32) {
    env.as_contract(id, || {
        let mut will = storage::load_will(env, will_id).ok().unwrap();
        will.beneficiaries = vec![
            env,
            Beneficiary {
                address: who,
                allocation: Allocation::Percentage(bp),
            },
        ];
        storage::save_will(env, &will);
    });
}

fn set_status(env: &Env, id: &Address, will_id: u64, status: WillStatus) {
    env.as_contract(id, || {
        let mut will = storage::load_will(env, will_id).ok().unwrap();
        will.status = status;
        storage::save_will(env, &will);
    });
}

#[test]
fn rollback_restores_snapshotted_beneficiaries() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let original = client.get_will(&will_id).beneficiaries;
    client.vr_snapshot(&will_id, &owner);
    set_beneficiaries(&env, &id, will_id, Address::generate(&env), 10_000);
    assert_ne!(client.get_will(&will_id).beneficiaries, original);
    client.vr_rollback(&will_id, &owner);
    assert_eq!(client.get_will(&will_id).beneficiaries, original);
    assert_eq!(client.vr_snapshot_count(&will_id), 0);
}

#[test]
fn rollback_without_snapshot_fails() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    assert!(client.try_vr_rollback(&will_id, &owner).is_err());
}

#[test]
fn rollback_history_is_bounded() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    for _ in 0..(VR_SNAPSHOT_CAP + 3) {
        client.vr_snapshot(&will_id, &owner);
    }
    assert_eq!(client.vr_snapshot_count(&will_id), VR_SNAPSHOT_CAP);
    assert_eq!(client.vr_snapshot_history(&will_id).len(), VR_SNAPSHOT_CAP);
}

#[test]
fn rollback_denied_to_non_owner() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_snapshot(&will_id, &owner);
    let stranger = Address::generate(&env);
    assert!(client.try_vr_rollback(&will_id, &stranger).is_err());
    assert!(client.try_vr_snapshot(&will_id, &stranger).is_err());
}

#[test]
fn rollback_blocked_after_will_is_released() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_snapshot(&will_id, &owner);
    set_status(&env, &id, will_id, WillStatus::Released);
    assert!(client.try_vr_rollback(&will_id, &owner).is_err());
    assert!(client.try_vr_snapshot(&will_id, &owner).is_err());
}

#[test]
fn rollback_rejects_inconsistent_snapshot() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    set_beneficiaries(&env, &id, will_id, Address::generate(&env), 4_000);
    client.vr_snapshot(&will_id, &owner);
    assert!(client.try_vr_rollback(&will_id, &owner).is_err());
    assert_eq!(client.vr_snapshot_count(&will_id), 1);
}

#[test]
fn rollback_writes_audit_entries() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_snapshot(&will_id, &owner);
    client.vr_rollback(&will_id, &owner);
    assert_eq!(client.vr_audit_count(&will_id), 2);
}
