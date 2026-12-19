//! Acceptance tests for issue #847: oracle decisions resolve will disputes.

#![cfg(test)]

use soroban_sdk::{testutils::Address as _, Address, Env};

use crate::{DisputeOutcome, DisputeOracle, WillContract, WillContractClient, WillStatus};

#[test]
fn oracle_resolution_applies_decision_and_closes_dispute() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let oracle = DisputeOracle::mock(&env, DisputeOutcome::Uphold);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_disputed_will_fixture(&owner);

    client.open_dispute(&will_id, &owner, &oracle.address());
    assert!(client.is_disputed(&will_id));
    client.resolve_dispute(&will_id, &oracle.address());
    assert!(!client.is_disputed(&will_id));
    assert_eq!(client.get_will(&will_id).status, WillStatus::Active);
}

#[test]
fn resolution_rejects_a_decision_from_an_unregistered_oracle() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let oracle = Address::generate(&env);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_disputed_will_fixture(&owner);
    client.open_dispute(&will_id, &owner, &oracle);
    assert!(client.try_resolve_dispute(&will_id, &oracle).is_err());
}
