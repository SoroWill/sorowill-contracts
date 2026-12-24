#![cfg(test)]

//! Coverage adjacent to issue #843 for the existing multi-token payout path.
//! Token swaps and LP routing do not exist in the current contract API.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn distributes_each_will_token_to_the_beneficiary() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token_a = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    let token_b = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token_a).mint(&owner, &1_000);
    StellarAssetClient::new(&env, &token_b).mint(&owner, &2_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let beneficiary = Address::generate(&env);
    let id = client.create_will(
        &owner,
        &vec![
            &env,
            (token_a.clone(), 1_000_i128),
            (token_b.clone(), 2_000_i128),
        ],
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
    env.ledger().with_mut(|l| l.timestamp += 91 * 86_400);
    client.trigger_will(&id, &None);
    env.ledger().with_mut(|l| l.timestamp += 8 * 86_400);
    client.release_inheritance(&id, &None);
    assert_eq!(
        TokenClient::new(&env, &token_a).balance(&beneficiary),
        1_000
    );
    assert_eq!(
        TokenClient::new(&env, &token_b).balance(&beneficiary),
        2_000
    );
}
