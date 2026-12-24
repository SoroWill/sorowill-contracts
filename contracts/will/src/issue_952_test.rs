#![cfg(test)]

//! Issue #952: contract constraint checking.
//!
//! Covers [`crate::contract_constraints::check_constraints`] against a will
//! built through `create_will`, both in its passing state and after
//! mutating it in-memory to break each constraint in turn.

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::contract_constraints::{check_constraints, satisfies_constraints, Constraint};
use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

fn create(env: &Env) -> (Address, u64, WillContractClient<'static>) {
    env.mock_all_auths();
    let owner = Address::generate(env);
    let beneficiary = Address::generate(env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(env, &token).mint(&owner, &1_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(env, &contract);
    let will_id = client.create_will(
        &owner,
        &vec![env, (token, 1_000_000_i128)],
        &vec![
            env,
            Beneficiary {
                address: beneficiary,
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![env],
        &0,
        &None,
        &0,
    );
    (owner, will_id, client)
}

#[test]
fn a_freshly_created_will_satisfies_every_constraint() {
    let env = Env::default();
    let (_owner, will_id, client) = create(&env);
    let will = client.get_will(&will_id);

    assert!(check_constraints(&env, &will).is_empty());
    assert!(satisfies_constraints(&env, &will));
}

#[test]
fn a_percentage_total_below_10000_violates_percentage_total_exact() {
    let env = Env::default();
    let (_owner, will_id, client) = create(&env);
    let mut will = client.get_will(&will_id);
    let addr = will.beneficiaries.get(0).unwrap().address;
    will.beneficiaries = vec![
        &env,
        Beneficiary {
            address: addr,
            allocation: Allocation::Percentage(5_000),
        },
    ];

    let violations = check_constraints(&env, &will);
    assert!(violations
        .iter()
        .any(|v| v.constraint == Constraint::PercentageTotalExact));
}

#[test]
fn a_negative_balance_violates_balances_non_negative() {
    let env = Env::default();
    let (_owner, will_id, client) = create(&env);
    let mut will = client.get_will(&will_id);
    let token = will.token.clone();
    will.balances.set(token, -1);

    let violations = check_constraints(&env, &will);
    assert!(violations
        .iter()
        .any(|v| v.constraint == Constraint::BalancesNonNegative));
}

#[test]
fn a_fixed_amount_total_above_balance_violates_fixed_amount_within_balance() {
    let env = Env::default();
    let (_owner, will_id, client) = create(&env);
    let mut will = client.get_will(&will_id);
    let addr = will.beneficiaries.get(0).unwrap().address;
    will.beneficiaries = vec![
        &env,
        Beneficiary {
            address: addr,
            allocation: Allocation::FixedAmount(will.balance + 1),
        },
    ];

    let violations = check_constraints(&env, &will);
    assert!(violations
        .iter()
        .any(|v| v.constraint == Constraint::FixedAmountWithinBalance));
}
