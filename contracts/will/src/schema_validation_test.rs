//! Tests for `schema_validation` (#946).

#![cfg(test)]

use soroban_sdk::{
    testutils::Address as _, token::StellarAssetClient, vec, Address, Env,
};

use crate::schema_validation::{is_schema_valid, validate_will_schema};
use crate::{
    storage, Allocation, Beneficiary, WillContract, WillContractClient, WillError,
};

fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();

    let owner = Address::generate(&env);
    let token_address = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address, 1_000_000_i128)],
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
        &0,
        &None,
        &0,
    );

    (env, contract_id, owner, will_id)
}

#[test]
fn a_freshly_created_will_passes_schema_validation() {
    let (env, contract_id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);

    assert!(is_schema_valid(&will));
    assert_eq!(validate_will_schema(&will), Ok(()));
}

#[test]
fn an_unsupported_schema_version_is_rejected() {
    let (env, contract_id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let mut will = client.get_will(&will_id);
    will.schema_version = u32::MAX;

    assert_eq!(
        validate_will_schema(&will),
        Err(WillError::UnsupportedSchemaVersion)
    );
    assert!(!is_schema_valid(&will));
}

#[test]
fn a_duplicate_beneficiary_address_is_rejected() {
    let (env, contract_id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let mut will = client.get_will(&will_id);
    let dup = will.beneficiaries.get(0).unwrap().address.clone();
    will.beneficiaries.push_back(Beneficiary {
        address: dup,
        allocation: Allocation::Percentage(0),
    });

    assert_eq!(
        validate_will_schema(&will),
        Err(WillError::DuplicateBeneficiary)
    );
}

#[test]
fn percentage_allocations_must_sum_to_10000_bps() {
    let (env, contract_id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let mut will = client.get_will(&will_id);
    will.beneficiaries.set(
        0,
        Beneficiary {
            address: will.beneficiaries.get(0).unwrap().address,
            allocation: Allocation::Percentage(9_999),
        },
    );

    assert_eq!(
        validate_will_schema(&will),
        Err(WillError::InvalidPercentages)
    );
}

#[test]
fn a_zero_fixed_amount_allocation_is_rejected() {
    let (env, contract_id, _owner, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let mut will = client.get_will(&will_id);
    will.beneficiaries.set(
        0,
        Beneficiary {
            address: will.beneficiaries.get(0).unwrap().address,
            allocation: Allocation::FixedAmount(0),
        },
    );

    assert_eq!(
        validate_will_schema(&will),
        Err(WillError::FixedAmountExceedsBalance)
    );
}

/// Validation never touches storage, so it can be run directly on a will
/// written via `storage::save_will` without going through a contract call.
#[test]
fn validation_works_on_a_will_loaded_directly_from_storage() {
    let (env, contract_id, _owner, will_id) = setup();
    let will = env.as_contract(&contract_id, || storage::load_will(&env, will_id).unwrap());

    assert!(is_schema_valid(&will));
}
