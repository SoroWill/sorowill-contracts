#![cfg(test)]

//! Multi-asset regression coverage associated with issue #842.
//!
//! The existing contract can account for multiple SEP-41 assets in one will.
//! Cross-chain bridges and remote asset mapping are not part of its API yet.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn will_preserves_balances_for_two_distinct_assets() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let asset_a = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    let asset_b = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &asset_a).mint(&owner, &10_000);
    StellarAssetClient::new(&env, &asset_b).mint(&owner, &20_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);

    let will_id = client.create_will(
        &owner,
        &vec![
            &env,
            (asset_a.clone(), 1_000_i128),
            (asset_b.clone(), 2_000_i128),
        ],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &1,
        &None,
        &0,
    );

    let will = client.get_will(&will_id);
    assert_eq!(will.balances.len(), 2);
    assert_eq!(will.balances.get(asset_a), Some(1_000));
    assert_eq!(will.balances.get(asset_b), Some(2_000));
}
