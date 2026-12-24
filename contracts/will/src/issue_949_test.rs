#![cfg(test)]

//! Issue #949: contract transformation.
//!
//! Covers [`crate::contract_transformation`]'s flatten/unflatten mapping
//! between the native `Beneficiary` list and its transport-friendly flat
//! form, including the round-trip check for percentage-only lists.

use soroban_sdk::{testutils::Address as _, vec, Address, Env};

use crate::contract_transformation::{from_flat, round_trips, to_flat};
use crate::{Allocation, Beneficiary};

#[test]
fn to_flat_maps_percentage_and_zeroes_fixed_amount() {
    let env = Env::default();
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let beneficiaries = vec![
        &env,
        Beneficiary {
            address: a.clone(),
            allocation: Allocation::Percentage(6_000),
        },
        Beneficiary {
            address: b.clone(),
            allocation: Allocation::FixedAmount(500),
        },
    ];

    let flat = to_flat(&env, &beneficiaries);
    assert_eq!(flat.len(), 2);
    assert_eq!(flat.get(0).unwrap(), (a, 6_000));
    assert_eq!(flat.get(1).unwrap(), (b, 0));
}

#[test]
fn from_flat_drops_zero_entries_and_rebuilds_percentage() {
    let env = Env::default();
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let flat = vec![&env, (a.clone(), 10_000u32), (b, 0u32)];

    let rebuilt = from_flat(&env, &flat);
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(rebuilt.get(0).unwrap().address, a);
    assert_eq!(
        rebuilt.get(0).unwrap().allocation,
        Allocation::Percentage(10_000)
    );
}

#[test]
fn round_trips_holds_for_percentage_only_lists() {
    let env = Env::default();
    let a = Address::generate(&env);
    let beneficiaries = vec![
        &env,
        Beneficiary {
            address: a,
            allocation: Allocation::Percentage(10_000),
        },
    ];
    assert!(round_trips(&env, &beneficiaries));
}

#[test]
fn round_trips_fails_for_fixed_amount_entries() {
    let env = Env::default();
    let a = Address::generate(&env);
    let beneficiaries = vec![
        &env,
        Beneficiary {
            address: a,
            allocation: Allocation::FixedAmount(100),
        },
    ];
    assert!(!round_trips(&env, &beneficiaries));
}
