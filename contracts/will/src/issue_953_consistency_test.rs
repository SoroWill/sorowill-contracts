#![cfg(test)]

//! Tests for consistency checks/repair (#953).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    contract_consistency::{check_consistency, is_consistent, repair_will, verify_will, Violation},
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
fn a_fresh_will_is_consistent() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let will = storage::load_will(&env, will_id).unwrap();
        assert!(is_consistent(&env, &will));
        assert!(check_consistency(&env, &will).is_empty());
    });
}

#[test]
fn detects_balance_mirror_mismatch() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let mut will = storage::load_will(&env, will_id).unwrap();
        will.balance += 1;
        storage::save_will(&env, &will);

        let violations = verify_will(&env, will_id).unwrap();
        assert_eq!(violations.get(0), Some(Violation::BalanceMirrorMismatch));
    });
}

#[test]
fn repair_fixes_the_balance_mirror() {
    let (env, contract_id, _owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        let mut will = storage::load_will(&env, will_id).unwrap();
        will.balance += 1;
        storage::save_will(&env, &will);

        let remaining = repair_will(&env, will_id).unwrap();
        assert!(remaining.is_empty());

        let fixed = storage::load_will(&env, will_id).unwrap();
        assert_eq!(
            fixed.balance,
            fixed.balances.get(fixed.token.clone()).unwrap()
        );
    });
}
