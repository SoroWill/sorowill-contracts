#![cfg(test)]

//! Acceptance tests for issue #859: emergency access to locked funds.
//!
//! These tests describe the expected interface and invariants for the
//! emergency flag, authorized quick withdrawal, and its audit record.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{ActionLogScope, Allocation, Beneficiary, EmergencyAction, WillContract, WillContractClient};

#[test]
fn emergency_withdrawal_requires_emergency_mode_and_records_the_action() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let beneficiary = Address::generate(&env);
    let will_id = client.create_will(
        &owner, &vec![&env, (token.clone(), 250_000_i128)],
        &vec![&env, Beneficiary { address: beneficiary, allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );

    client.set_emergency_mode(&owner, &true);
    client.emergency_withdraw(&will_id, &owner, &token, &250_000);

    assert_eq!(StellarAssetClient::new(&env, &token).balance(&owner), 1_000_000);
    assert_eq!(client.get_will(&will_id).balance, 0);
    let actions = client.get_emergency_actions(&ActionLogScope::Will(will_id), &None, &10);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions.get(0).unwrap().action, EmergencyAction::EmergencyWithdrawal);
    assert_eq!(actions.get(0).unwrap().actor, Some(owner));
}

#[test]
fn emergency_withdrawal_is_rejected_when_emergency_mode_is_disabled() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_will(
        &owner, &vec![&env, (token.clone(), 250_000_i128)],
        &vec![&env, Beneficiary { address: Address::generate(&env), allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );

    assert!(client.try_emergency_withdraw(&will_id, &owner, &token, &250_000).is_err());
    assert_eq!(client.get_will(&will_id).balance, 250_000);
    assert!(client.get_emergency_actions(&ActionLogScope::Will(will_id), &None, &10).is_empty());
}
