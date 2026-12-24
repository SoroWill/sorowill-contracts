#![cfg(test)]

//! Batch-size regression coverage associated with issue #841.
//!
//! The current contract has a fixed batch cap. These tests pin its empty and
//! maximum-size boundaries; there is not yet a configurable cap API.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env, Vec};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

type Spec = (
    Vec<(Address, i128)>,
    Vec<Beneficiary>,
    u64,
    u64,
    Vec<Address>,
    u32,
);

#[test]
fn batch_create_rejects_empty_batch_without_creating_wills() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &100_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let empty: Vec<Spec> = Vec::new(&env);

    assert_eq!(
        client.try_batch_create_wills(&owner, &empty),
        Err(Ok(WillError::TooManyBeneficiaries.into()))
    );
    assert!(client.get_wills_by_owner(&owner, &None, &10).is_empty());
}

#[test]
fn batch_create_accepts_the_fixed_maximum_of_ten() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let mut specs: Vec<Spec> = Vec::new(&env);
    for _ in 0..10 {
        specs.push_back((
            vec![&env, (token.clone(), 1_000_i128)],
            vec![
                &env,
                Beneficiary {
                    address: Address::generate(&env),
                    allocation: Allocation::Percentage(10_000),
                },
            ],
            90,
            7,
            vec![&env],
            1,
        ));
    }

    assert_eq!(client.batch_create_wills(&owner, &specs).len(), 10);
}
