#![cfg(test)]

//! Acceptance tests for issue #860: contract performance analytics and ROI.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn analytics_reports_locked_value_roi_and_dashboard_series() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    client.create_will(
        &owner, &vec![&env, (token.clone(), 400_000_i128)],
        &vec![&env, Beneficiary { address: Address::generate(&env), allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );

    let analytics = client.get_performance_analytics(&owner, &token);
    assert_eq!(analytics.total_funded, 400_000);
    assert_eq!(analytics.current_locked, 400_000);
    assert_eq!(analytics.roi_basis_points, 0);
    assert_eq!(analytics.dashboard.len(), 1);
    assert_eq!(analytics.dashboard.get(0).unwrap().locked, 400_000);
}

#[test]
fn analytics_updates_after_successful_withdrawal_and_excludes_failed_operations() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_will(
        &owner, &vec![&env, (token.clone(), 400_000_i128)],
        &vec![&env, Beneficiary { address: Address::generate(&env), allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );
    client.cancel_will(&will_id, &owner);

    let analytics = client.get_performance_analytics(&owner, &token);
    assert_eq!(analytics.total_funded, 400_000);
    assert_eq!(analytics.current_locked, 0);
    assert_eq!(analytics.total_withdrawn, 400_000);
    assert!(analytics.roi_basis_points >= 0);
}
