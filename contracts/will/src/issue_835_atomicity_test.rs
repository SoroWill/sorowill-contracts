#![cfg(test)]

//! Atomicity regression coverage for issue #835.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

#[test]
fn failed_batch_create_rolls_back_prior_will_storage_and_token_transfers() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let spec = |amount, bps| {
        (
            vec![&env, (token.clone(), amount)],
            vec![
                &env,
                Beneficiary {
                    address: Address::generate(&env),
                    allocation: Allocation::Percentage(bps),
                },
            ],
            90_u64,
            7_u64,
            vec![&env],
            1_u32,
        )
    };
    let specs = vec![&env, spec(100_000, 10_000), spec(200_000, 9_000)];

    assert_eq!(
        client.try_batch_create_wills(&owner, &specs),
        Err(Ok(WillError::InvalidPercentages.into()))
    );
    assert!(client.get_wills_by_owner(&owner, &None, &10).is_empty());
    assert_eq!(
        soroban_sdk::token::Client::new(&env, &token).balance(&contract),
        0
    );
    assert_eq!(
        soroban_sdk::token::Client::new(&env, &token).balance(&owner),
        1_000_000
    );
}
