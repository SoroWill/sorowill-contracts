#![cfg(test)]

//! Issue #853: portfolio coverage for several assets, allocation updates,
//! and redistribution of every held asset at release.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

const DAY: u64 = 86_400;

#[test]
fn multi_asset_portfolio_tracks_reallocation_and_releases_each_token() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let token_a = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    let token_b = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token_a).mint(&owner, &1_000_000);
    StellarAssetClient::new(&env, &token_b).mint(&owner, &1_000_000);
    let token_a_client = TokenClient::new(&env, &token_a);
    let token_b_client = TokenClient::new(&env, &token_b);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_a.clone(), 400_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: alice.clone(),
                allocation: Allocation::Percentage(5_000),
            },
            Beneficiary {
                address: bob.clone(),
                allocation: Allocation::Percentage(5_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );
    client.top_up(&will_id, &owner, &token_b, &600_000);
    client.update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: alice.clone(),
                allocation: Allocation::Percentage(7_000),
            },
            Beneficiary {
                address: bob.clone(),
                allocation: Allocation::Percentage(3_000),
            },
        ],
    );
    let portfolio = client.get_will(&will_id);
    assert_eq!(portfolio.balances.len(), 2);
    assert_eq!(portfolio.balances.get(token_a.clone()), Some(400_000));
    assert_eq!(portfolio.balances.get(token_b.clone()), Some(600_000));
    assert_eq!(
        portfolio.beneficiaries.get(0).unwrap().allocation,
        Allocation::Percentage(7_000)
    );
    assert_eq!(
        portfolio.beneficiaries.get(1).unwrap().allocation,
        Allocation::Percentage(3_000)
    );

    env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|ledger| ledger.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);
    assert_eq!(token_a_client.balance(&alice), 280_000);
    assert_eq!(token_a_client.balance(&bob), 120_000);
    assert_eq!(token_b_client.balance(&alice), 420_000);
    assert_eq!(token_b_client.balance(&bob), 180_000);
}
