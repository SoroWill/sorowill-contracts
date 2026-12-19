#![cfg(test)]

//! Acceptance tests for issue #862: version history, rollback, and migration.

use soroban_sdk::{testutils::Address as _, Address, Env};

use crate::{WillContract, WillContractClient};

#[test]
fn rollback_restores_previous_version_and_migrates_contract_data() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let previous_wasm = soroban_sdk::BytesN::from_array(&env, &[3; 32]);
    let current_wasm = soroban_sdk::BytesN::from_array(&env, &[4; 32]);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    client.record_contract_version(&admin, &1, &previous_wasm);
    client.record_contract_version(&admin, &2, &current_wasm);
    client.rollback_contract(&admin, &1);

    assert_eq!(client.get_active_contract_version(), 1);
    assert_eq!(client.get_active_wasm_hash(), previous_wasm);
    assert_eq!(client.get_contract_version_history().len(), 2);
    assert!(client.last_rollback_migrated_data());
}

#[test]
fn rollback_rejects_unknown_versions_without_changing_active_version() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let wasm_hash = soroban_sdk::BytesN::from_array(&env, &[5; 32]);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    client.record_contract_version(&admin, &3, &wasm_hash);
    assert!(client.try_rollback_contract(&admin, &99).is_err());
    assert_eq!(client.get_active_contract_version(), 3);
}
