#![cfg(test)]

//! Tests for atomic multi-step will mutation (#955).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    contract_atomicity::{run_atomic, run_atomic_or_err, Step},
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
fn all_steps_succeed_and_commit() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let step1: Step = &|will| {
            will.balance += 1;
            Ok(())
        };
        let step2: Step = &|will| {
            will.balance += 1;
            Ok(())
        };

        let before = storage::load_will(&env, will_id).unwrap().balance;
        run_atomic(&env, will_id, &[step1, step2]).unwrap();
        let after = storage::load_will(&env, will_id).unwrap().balance;

        assert_eq!(after, before + 2);
    });
}

#[test]
fn a_failing_step_rolls_back_all_effects() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let before = storage::load_will(&env, will_id).unwrap().balance;

        let step1: Step = &|will| {
            will.balance += 1;
            Ok(())
        };
        let step2: Step = &|_will| Err(WillError::AtomicOperationFailed);

        let result = run_atomic(&env, will_id, &[step1, step2]);
        assert_eq!(result, Err(WillError::AtomicOperationFailed));

        let after = storage::load_will(&env, will_id).unwrap().balance;
        assert_eq!(after, before, "storage must be untouched on rollback");
    });
}

#[test]
fn run_atomic_or_err_normalizes_the_error() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let step: Step = &|_will| Err(WillError::WillNotFound);
        let result = run_atomic_or_err(&env, will_id, &[step]);
        assert_eq!(result, Err(WillError::AtomicOperationFailed));
    });
}
