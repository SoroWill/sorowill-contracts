#![cfg(test)]

//! Tests for checksum-based integrity verification (#954).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    contract_integrity::{assert_integrity, record_checksum, reset_checksum, verify_integrity},
    storage, Allocation, Beneficiary, WillContract, WillContractClient, WillError,
};

fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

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
fn verify_fails_without_a_recorded_checksum() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        assert_eq!(
            verify_integrity(&env, will_id),
            Err(WillError::NoDurableSnapshot)
        );
    });
}

#[test]
fn verify_passes_when_unchanged_since_recording() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        record_checksum(&env, will_id).unwrap();
        assert_eq!(verify_integrity(&env, will_id), Ok(true));
        assert!(assert_integrity(&env, will_id).is_ok());
    });
}

#[test]
fn verify_detects_corruption_then_reset_recovers() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        record_checksum(&env, will_id).unwrap();

        let mut will = storage::load_will(&env, will_id).unwrap();
        will.balance += 1;
        storage::save_will(&env, &will);

        assert_eq!(verify_integrity(&env, will_id), Ok(false));
        assert_eq!(
            assert_integrity(&env, will_id),
            Err(WillError::IntegrityCheckFailed)
        );

        reset_checksum(&env, will_id).unwrap();
        assert_eq!(verify_integrity(&env, will_id), Ok(true));
    });
}
