#![cfg(test)]

//! Issue #951: contract validation rules.
//!
//! Covers [`crate::contract_validation_rules::run_rules`] against wills
//! built through the real `create_will` entry point (so `Will` fields other
//! than the ones under test are realistic), plus a hand-built `Will` for the
//! "no beneficiary at all" case that `create_will` itself forbids.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::contract_validation_rules::{is_valid, run_rules};
use crate::{Allocation, Beneficiary, WillContract, WillContractClient};
use soroban_sdk::symbol_short;

#[test]
fn a_will_created_through_create_will_passes_all_rules() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let beneficiary = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: beneficiary,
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
    let will = client.get_will(&will_id);

    let violations = run_rules(&env, &will);
    assert!(violations.is_empty());
    assert!(is_valid(&env, &will));
}

#[test]
fn a_will_with_no_beneficiaries_violates_has_beneficiary_rule() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);

    // `create_will` itself rejects an empty beneficiary list, so build the
    // scenario by fetching a valid will and clearing its beneficiaries
    // in-memory (this module validates `Will` values, not storage writes).
    let beneficiary = Address::generate(&env);
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: beneficiary,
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
    let mut will = client.get_will(&will_id);
    will.beneficiaries = vec![&env];

    let violations = run_rules(&env, &will);
    assert!(violations
        .iter()
        .any(|v| v.rule_name == symbol_short!("hasbenef")));
    assert!(!is_valid(&env, &will));
}

#[test]
fn a_will_with_a_zero_percentage_beneficiary_violates_the_rule() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let a = Address::generate(&env);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: a.clone(),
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
    let mut will = client.get_will(&will_id);
    will.beneficiaries = vec![
        &env,
        Beneficiary {
            address: a,
            allocation: Allocation::Percentage(0),
        },
    ];

    let violations = run_rules(&env, &will);
    assert!(violations
        .iter()
        .any(|v| v.rule_name == symbol_short!("nozerobp")));
}
