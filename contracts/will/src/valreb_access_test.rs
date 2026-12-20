#![cfg(test)]

//! Tests for issue #922: role-based access control (`will_access`).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::will_access::VrRole;
use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

/// Creates a funded single-beneficiary will. Returns `(env, contract, owner, will_id)`.
pub(crate) fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &soroban_sdk::Vec::new(&env),
        &0,
        &None,
        &0,
    );
    (env, contract_id, owner, will_id)
}

#[test]
fn access_owner_can_grant_and_read_role() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    assert_eq!(client.vr_get_role(&will_id, &who), None);
    client.vr_grant_role(&will_id, &who, &VrRole::Auditor);
    assert_eq!(client.vr_get_role(&will_id, &who), Some(VrRole::Auditor));
    assert!(client.vr_is_authorized(&will_id, &who));
}

#[test]
fn access_owner_is_authorized_without_a_role() {
    let (env, id, owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    assert!(client.vr_is_authorized(&will_id, &owner));
    assert!(!client.vr_is_authorized(&will_id, &Address::generate(&env)));
}

#[test]
fn access_double_grant_is_rejected() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    client.vr_grant_role(&will_id, &who, &VrRole::Executor);
    assert!(client
        .try_vr_grant_role(&will_id, &who, &VrRole::Guardian)
        .is_err());
}

#[test]
fn access_revoke_removes_role() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    client.vr_grant_role(&will_id, &who, &VrRole::Guardian);
    client.vr_revoke_role(&will_id, &who);
    assert_eq!(client.vr_get_role(&will_id, &who), None);
    assert!(client.try_vr_revoke_role(&will_id, &who).is_err());
}

#[test]
fn access_grant_on_missing_will_fails() {
    let (env, id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &id);
    let who = Address::generate(&env);
    assert!(client
        .try_vr_grant_role(&(will_id + 99), &who, &VrRole::Auditor)
        .is_err());
}
