#![cfg(test)]

//! Tests for the contract recovery mechanism (#958).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::contract_recovery::{
    clear_recovery_point, create_recovery_point, has_recovery_point, recover_will,
};
use crate::errors::WillError;
use crate::{storage, Allocation, Beneficiary, WillContract, WillContractClient};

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
fn no_recovery_point_exists_before_one_is_created() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        assert!(!has_recovery_point(&env, will_id));
    });
}

#[test]
fn recovery_restores_a_mutated_will_back_to_the_snapshot() {
    let (env, contract_id, owner, will_id) = setup();

    let original_balance = env.as_contract(&contract_id, || {
        create_recovery_point(&env, will_id, &owner).unwrap();
        assert!(has_recovery_point(&env, will_id));

        // Mutate the will's balance directly, simulating damage caused by a
        // failed operation.
        let mut will = storage::load_will(&env, will_id).unwrap();
        let original_balance = will.balance;
        will.balance = 0;
        storage::save_will(&env, &will);
        assert_eq!(storage::load_will(&env, will_id).unwrap().balance, 0);
        original_balance
    });
    env.as_contract(&contract_id, || {
        recover_will(&env, will_id, &owner).unwrap();
        assert_eq!(
            storage::load_will(&env, will_id).unwrap().balance,
            original_balance
        );
    });
}

#[test]
fn recovery_fails_without_a_recovery_point() {
    let (env, contract_id, owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        assert_eq!(
            recover_will(&env, will_id, &owner),
            Err(WillError::NoRecoveryPoint)
        );
    });
}

#[test]
fn only_the_owner_may_create_or_use_a_recovery_point() {
    let (env, contract_id, owner, will_id) = setup();
    let stranger = Address::generate(&env);

    env.as_contract(&contract_id, || {
        assert_eq!(
            create_recovery_point(&env, will_id, &stranger),
            Err(WillError::NotOwner)
        );
    });
    env.as_contract(&contract_id, || {
        create_recovery_point(&env, will_id, &owner).unwrap();
    });
    env.as_contract(&contract_id, || {
        assert_eq!(
            recover_will(&env, will_id, &stranger),
            Err(WillError::NotOwner)
        );
    });
}

#[test]
fn clearing_a_recovery_point_removes_it() {
    let (env, contract_id, owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        create_recovery_point(&env, will_id, &owner).unwrap();
        assert!(has_recovery_point(&env, will_id));
        clear_recovery_point(&env, will_id);
        assert!(!has_recovery_point(&env, will_id));
    });
}
