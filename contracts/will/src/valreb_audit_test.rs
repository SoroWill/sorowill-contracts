#![cfg(test)]

//! Tests for issue #921: audit trail (`will_audit`).

use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Ledger},
    Address,
};

use crate::valreb_access_test::setup;
use crate::will_access::VrRole;
use crate::will_audit::VR_AUDIT_CAP;
use crate::WillContractClient;

#[test]
fn audit_grant_records_actor_and_timestamp() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    env.ledger().set_timestamp(1_700_000_500);
    client.vr_grant_role(&will_id, &who, &VrRole::Auditor);
    let log = client.vr_audit_log(&will_id, &owner);
    assert_eq!(log.len(), 1);
    let entry = log.get(0).unwrap();
    assert_eq!(entry.seq, 0);
    assert_eq!(entry.timestamp, 1_700_000_500);
    assert_eq!(entry.actor, owner);
    assert_eq!(entry.action, symbol_short!("grant"));
}

#[test]
fn audit_entries_are_ordered_and_counted() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    client.vr_grant_role(&will_id, &who, &VrRole::Executor);
    client.vr_revoke_role(&will_id, &who);
    assert_eq!(client.vr_audit_count(&will_id), 2);
    let log = client.vr_audit_log(&will_id, &owner);
    assert_eq!(log.get(0).unwrap().action, symbol_short!("grant"));
    assert_eq!(log.get(1).unwrap().action, symbol_short!("revoke"));
}

#[test]
fn audit_log_is_bounded_ring_buffer() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    for _ in 0..(VR_AUDIT_CAP + 5) / 2 + 1 {
        client.vr_grant_role(&will_id, &who, &VrRole::Executor);
        client.vr_revoke_role(&will_id, &who);
    }
    let total = client.vr_audit_count(&will_id);
    assert!(total > VR_AUDIT_CAP as u64);
    let log = client.vr_audit_log(&will_id, &owner);
    assert_eq!(log.len(), VR_AUDIT_CAP);
    assert_eq!(log.get(0).unwrap().seq, total - VR_AUDIT_CAP as u64);
    assert_eq!(log.get(VR_AUDIT_CAP - 1).unwrap().seq, total - 1);
}

#[test]
fn audit_log_readable_by_auditor_but_not_stranger() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let auditor = Address::generate(&env);
    let stranger = Address::generate(&env);
    client.vr_grant_role(&will_id, &auditor, &VrRole::Auditor);
    assert_eq!(client.vr_audit_log(&will_id, &auditor).len(), 1);
    assert!(client.try_vr_audit_log(&will_id, &stranger).is_err());
}

#[test]
fn audit_log_denied_to_non_auditor_role() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let exec = Address::generate(&env);
    client.vr_grant_role(&will_id, &exec, &VrRole::Executor);
    assert!(client.try_vr_audit_log(&will_id, &exec).is_err());
}
