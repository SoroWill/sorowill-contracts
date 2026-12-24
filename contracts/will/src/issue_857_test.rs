#![cfg(test)]

//! Distribution regression coverage for issue #857.
//! Multiple named beneficiaries share the contract-held token balance using
//! their configured percentages, with the final recipient receiving its
//! exact configured share.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn distribution_splits_balance_across_multiple_beneficiaries() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let asset = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &asset).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &asset);
    let client = WillContractClient::new(&env, &env.register(WillContract, ()));
    let members = [
        Address::generate(&env),
        Address::generate(&env),
        Address::generate(&env),
    ];
    let id = client.create_will(
        &owner,
        &vec![&env, (asset, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: members[0].clone(),
                allocation: Allocation::Percentage(5_000),
            },
            Beneficiary {
                address: members[1].clone(),
                allocation: Allocation::Percentage(3_000),
            },
            Beneficiary {
                address: members[2].clone(),
                allocation: Allocation::Percentage(2_000),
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

    assert_eq!(token.balance(&members[0]), 500_000);
    assert_eq!(token.balance(&members[1]), 300_000);
    assert_eq!(token.balance(&members[2]), 200_000);
    assert_eq!(token.balance(&client.address), 0);
}
