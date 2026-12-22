#![cfg(test)]

//! Tests for ledger-based benchmarking (#932).

use soroban_sdk::{symbol_short, testutils::Ledger, Env};

use crate::{
    contract_benchmark::{benchmark_result, compare_benchmarks, end_benchmark, start_benchmark},
    WillContract,
};

#[test]
fn end_without_start_elapses_zero() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    env.as_contract(&contract_id, || {
        let elapsed = end_benchmark(&env, symbol_short!("never"));
        assert_eq!(elapsed, 0);
    });
}

#[test]
fn records_elapsed_ledgers_between_start_and_end() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let name = symbol_short!("op_a");

    env.as_contract(&contract_id, || {
        start_benchmark(&env, name.clone());
    });

    env.ledger().with_mut(|l| l.sequence_number += 5);

    env.as_contract(&contract_id, || {
        let elapsed = end_benchmark(&env, name.clone());
        assert_eq!(elapsed, 5);
        assert_eq!(benchmark_result(&env, name), Some(5));
    });
}

#[test]
fn compare_benchmarks_reports_the_difference() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let a = symbol_short!("a");
    let b = symbol_short!("b");

    env.as_contract(&contract_id, || {
        start_benchmark(&env, a.clone());
    });
    env.ledger().with_mut(|l| l.sequence_number += 3);
    env.as_contract(&contract_id, || {
        end_benchmark(&env, a.clone());
        start_benchmark(&env, b.clone());
    });
    env.ledger().with_mut(|l| l.sequence_number += 7);
    env.as_contract(&contract_id, || {
        end_benchmark(&env, b.clone());
        assert_eq!(compare_benchmarks(&env, a, b), 3 - 7);
    });
}
