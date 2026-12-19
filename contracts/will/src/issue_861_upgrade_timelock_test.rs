#![cfg(test)]

//! Acceptance tests for issue #861: transparent, cancellable upgrade timelock.

use soroban_sdk::{testutils::{Address as _, Ledger}, Address, Env};

use crate::{WillContract, WillContractClient};

#[test]
fn queued_upgrade_waits_for_delay_and_is_visible_to_anyone() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let wasm_hash = soroban_sdk::BytesN::from_array(&env, &[7; 32]);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    client.queue_upgrade(&admin, &wasm_hash);
    let queued = client.get_queued_upgrade();
    assert_eq!(queued.unwrap().wasm_hash, wasm_hash);
    assert!(client.try_execute_upgrade().is_err());

    env.ledger().set_timestamp(1_700_000_000 + client.upgrade_delay_seconds());
    assert!(client.try_execute_upgrade().is_ok());
    assert!(client.get_queued_upgrade().is_none());
}

#[test]
fn queued_upgrade_can_be_cancelled_before_execution() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let wasm_hash = soroban_sdk::BytesN::from_array(&env, &[9; 32]);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    client.queue_upgrade(&admin, &wasm_hash);
    client.cancel_upgrade(&admin);
    assert!(client.get_queued_upgrade().is_none());
    assert!(client.try_execute_upgrade().is_err());
}
