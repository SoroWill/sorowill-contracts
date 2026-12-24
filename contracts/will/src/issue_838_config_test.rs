#![cfg(test)]

//! Contract parameter defaults and boundaries for issue #838.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

#[test]
fn documented_configuration_bounds_are_accepted_and_rejected_at_edges() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let beneficiaries = vec![
        &env,
        Beneficiary {
            address: Address::generate(&env),
            allocation: Allocation::Percentage(10_000),
        },
    ];
    let tokens = vec![&env, (token, 100_000_i128)];
    let guardians = vec![&env];

    let id = client.create_will(
        &owner,
        &tokens,
        &beneficiaries,
        &3650,
        &1,
        &guardians,
        &0,
        &None,
        &0,
    );
    let will = client.get_will(&id);
    assert_eq!(will.checkin_period_days, 3650);
    assert_eq!(will.grace_period_days, 1);
    assert_eq!(
        client.try_create_will(
            &owner,
            &tokens,
            &beneficiaries,
            &3651,
            &1,
            &guardians,
            &0,
            &None,
            &0
        ),
        Err(Ok(WillError::InvalidPeriod.into()))
    );
}
