#![cfg(test)]

//! Issue #950: contract normalization.
//!
//! Covers [`crate::contract_normalization::normalize`]: merging duplicate
//! addresses, dropping zero-bp entries, and canonical address ordering.

use soroban_sdk::{testutils::Address as _, vec, Address, Env};

use crate::contract_normalization::normalize;
use crate::{Allocation, Beneficiary};

#[test]
fn merges_duplicate_addresses_by_summing_percentages() {
    let env = Env::default();
    let a = Address::generate(&env);
    let raw = vec![
        &env,
        Beneficiary {
            address: a.clone(),
            allocation: Allocation::Percentage(3_000),
        },
        Beneficiary {
            address: a.clone(),
            allocation: Allocation::Percentage(7_000),
        },
    ];

    let normalized = normalize(&env, &raw);
    assert_eq!(normalized.len(), 1);
    assert_eq!(
        normalized.get(0).unwrap().allocation,
        Allocation::Percentage(10_000)
    );
}

#[test]
fn drops_zero_bp_entries() {
    let env = Env::default();
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let raw = vec![
        &env,
        Beneficiary {
            address: a,
            allocation: Allocation::Percentage(0),
        },
        Beneficiary {
            address: b.clone(),
            allocation: Allocation::Percentage(10_000),
        },
    ];

    let normalized = normalize(&env, &raw);
    assert_eq!(normalized.len(), 1);
    assert_eq!(normalized.get(0).unwrap().address, b);
}

#[test]
fn result_is_deterministically_ordered_regardless_of_input_order() {
    let env = Env::default();
    let a = Address::generate(&env);
    let b = Address::generate(&env);

    let forward = vec![
        &env,
        Beneficiary {
            address: a.clone(),
            allocation: Allocation::Percentage(4_000),
        },
        Beneficiary {
            address: b.clone(),
            allocation: Allocation::Percentage(6_000),
        },
    ];
    let reversed = vec![
        &env,
        Beneficiary {
            address: b,
            allocation: Allocation::Percentage(6_000),
        },
        Beneficiary {
            address: a,
            allocation: Allocation::Percentage(4_000),
        },
    ];

    let n1 = normalize(&env, &forward);
    let n2 = normalize(&env, &reversed);
    assert_eq!(n1.len(), n2.len());
    for i in 0..n1.len() {
        assert_eq!(n1.get(i), n2.get(i));
    }
}
