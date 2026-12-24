#![cfg(test)]

//! Central input validation regression coverage for issue #836.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

#[test]
fn create_will_checks_period_ranges_and_percentage_types() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let beneficiary = Beneficiary {
        address: Address::generate(&env),
        allocation: Allocation::Percentage(10_000),
    };
    let tokens = vec![&env, (token, 100_000_i128)];
    let beneficiaries = vec![&env, beneficiary.clone()];
    let guardians = vec![&env];

    assert_eq!(
        client.try_create_will(
            &owner,
            &tokens,
            &beneficiaries,
            &0,
            &7,
            &guardians,
            &0,
            &None,
            &0
        ),
        Err(Ok(WillError::InvalidPeriod.into()))
    );
    assert_eq!(
        client.try_create_will(
            &owner,
            &tokens,
            &beneficiaries,
            &3651,
            &7,
            &guardians,
            &0,
            &None,
            &0
        ),
        Err(Ok(WillError::InvalidPeriod.into()))
    );

    let invalid_beneficiary = Beneficiary {
        address: beneficiary.address,
        allocation: Allocation::Percentage(10_001),
    };
    assert_eq!(
        client.try_create_will(
            &owner,
            &tokens,
            &vec![&env, invalid_beneficiary],
            &90,
            &7,
            &guardians,
            &0,
            &None,
            &0
        ),
        Err(Ok(WillError::InvalidPercentages.into()))
    );
}
