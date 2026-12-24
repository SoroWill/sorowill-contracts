#![cfg(test)]

//! Issue #854: lock and exposure limits, and risk containment through
//! authorization, allocation validation, and atomic failed payouts. The
//! current contract has no separate hedge operation.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn portfolio_risk_limits_reject_overexposure_and_invalid_allocation_changes() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let beneficiary = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &2_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: beneficiary.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    // A deposit beyond the token owner's available balance must not increase
    // either the contract's portfolio exposure or its stored balance.
    let excessive = client.try_top_up(&will_id, &owner, &token, &1_000_001);
    assert!(excessive.is_err());
    assert_eq!(
        client.get_will(&will_id).balances.get(token.clone()),
        Some(1_000_000)
    );

    let invalid_allocation = client.try_update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: beneficiary,
                allocation: Allocation::Percentage(9_999),
            },
        ],
    );
    assert!(invalid_allocation.is_err());
    let unchanged = client.get_will(&will_id);
    assert_eq!(
        unchanged.beneficiaries.get(0).unwrap().allocation,
        Allocation::Percentage(10_000)
    );
}
