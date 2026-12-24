#![cfg(test)]

//! Tests for issue #919: expiration handling (`will_expiry`).

use soroban_sdk::{
    testutils::{Address as _, Events, Ledger},
    Address,
};

use crate::valreb_access_test::setup;
use crate::will_access::VrRole;
use crate::will_expiry::VR_MAX_EXPIRY_SECS;
use crate::WillContractClient;

const NOW: u64 = 1_700_000_000;

#[test]
fn expiry_not_expired_before_deadline() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    assert_eq!(client.vr_get_expiry(&will_id), None);
    assert!(!client.vr_is_expired(&will_id));
    client.vr_set_expiry(&will_id, &owner, &(NOW + 1_000));
    assert_eq!(client.vr_get_expiry(&will_id), Some(NOW + 1_000));
    assert!(!client.vr_is_expired(&will_id));
    assert_eq!(client.vr_time_to_expiry(&will_id), Some(1_000));
    assert!(!client.vr_check_expiry(&will_id, &owner));
}

#[test]
fn expiry_detected_at_deadline_and_alert_emitted() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_set_expiry(&will_id, &owner, &(NOW + 1_000));
    env.ledger().set_timestamp(NOW + 1_000);
    assert!(client.vr_is_expired(&will_id));
    assert_eq!(client.vr_time_to_expiry(&will_id), Some(0));
    assert!(client.vr_check_expiry(&will_id, &owner));
    assert!(!env.events().all().events().is_empty());
}

#[test]
fn expiry_alert_is_recorded_once() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_set_expiry(&will_id, &owner, &(NOW + 10));
    env.ledger().set_timestamp(NOW + 20);
    let before = client.vr_audit_count(&will_id);
    assert!(client.vr_check_expiry(&will_id, &owner));
    assert!(client.vr_check_expiry(&will_id, &owner));
    assert_eq!(client.vr_audit_count(&will_id), before + 1);
}

#[test]
fn expiry_renewal_extends_and_rearms() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_set_expiry(&will_id, &owner, &(NOW + 10));
    env.ledger().set_timestamp(NOW + 20);
    assert!(client.vr_check_expiry(&will_id, &owner));
    client.vr_renew_expiry(&will_id, &owner, &(NOW + 5_000));
    assert!(!client.vr_is_expired(&will_id));
    assert!(!client.vr_check_expiry(&will_id, &owner));
    env.ledger().set_timestamp(NOW + 5_000);
    let before = client.vr_audit_count(&will_id);
    assert!(client.vr_check_expiry(&will_id, &owner));
    assert_eq!(client.vr_audit_count(&will_id), before + 1);
}

#[test]
fn expiry_renewal_must_move_forward() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    client.vr_set_expiry(&will_id, &owner, &(NOW + 1_000));
    assert!(client
        .try_vr_renew_expiry(&will_id, &owner, &(NOW + 1_000))
        .is_err());
    assert!(client
        .try_vr_renew_expiry(&will_id, &owner, &(NOW + 500))
        .is_err());
}

#[test]
fn expiry_bounds_are_enforced() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    assert!(client.try_vr_set_expiry(&will_id, &owner, &NOW).is_err());
    assert!(client
        .try_vr_set_expiry(&will_id, &owner, &(NOW + VR_MAX_EXPIRY_SECS + 1))
        .is_err());
    client.vr_set_expiry(&will_id, &owner, &(NOW + VR_MAX_EXPIRY_SECS));
}

#[test]
fn expiry_check_without_expiry_fails() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    assert!(client.try_vr_check_expiry(&will_id, &owner).is_err());
}

#[test]
fn expiry_roles_gate_check_and_set() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let keeper = Address::generate(&env);
    let stranger = Address::generate(&env);
    client.vr_set_expiry(&will_id, &owner, &(NOW + 10));
    assert!(client.try_vr_check_expiry(&will_id, &stranger).is_err());
    client.vr_grant_role(&will_id, &keeper, &VrRole::Executor);
    assert!(!client.vr_check_expiry(&will_id, &keeper));
    assert!(client
        .try_vr_set_expiry(&will_id, &keeper, &(NOW + 20))
        .is_err());
    assert!(client
        .try_vr_renew_expiry(&will_id, &keeper, &(NOW + 20))
        .is_err());
}
