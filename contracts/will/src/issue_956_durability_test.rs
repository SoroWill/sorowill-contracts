#![cfg(test)]

//! Tests for durable snapshot / recovery (#956).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    contract_durability::{clear_snapshot, has_snapshot, persist_snapshot, recover_from_snapshot},
    errors::WillError,
    storage, Allocation, Beneficiary, WillContract, WillContractClient,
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
fn no_snapshot_exists_before_persisting_one() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        assert!(!has_snapshot(&env, will_id));
        assert_eq!(
            recover_from_snapshot(&env, will_id),
            Err(WillError::NoDurableSnapshot)
        );
    });
}

#[test]
fn recovery_restores_the_snapshotted_state() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        persist_snapshot(&env, will_id).unwrap();
        assert!(has_snapshot(&env, will_id));

        let mut will = storage::load_will(&env, will_id).unwrap();
        will.balance = 0;
        will.balances.set(will.token.clone(), 0);
        storage::save_will(&env, &will);

        let recovered = recover_from_snapshot(&env, will_id).unwrap();
        assert_eq!(recovered.balance, 1_000_000);

        let live = storage::load_will(&env, will_id).unwrap();
        assert_eq!(live.balance, 1_000_000);
    });
}

#[test]
fn clear_removes_the_recovery_point() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        persist_snapshot(&env, will_id).unwrap();
        assert!(has_snapshot(&env, will_id));

        clear_snapshot(&env, will_id);
        assert!(!has_snapshot(&env, will_id));
    });
}
