#![cfg(test)]

//! Tests for operation-frequency profiling (#933).

use soroban_sdk::{symbol_short, Env};

use crate::{
    contract_profiling::{hot_ops, op_count, profile_report, record_op, reset_profile},
    WillContract,
};

#[test]
fn records_and_counts_operations() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let op = symbol_short!("transfer");

    env.as_contract(&contract_id, || {
        assert_eq!(op_count(&env, op.clone()), 0);
        record_op(&env, op.clone());
        record_op(&env, op.clone());
        record_op(&env, op.clone());
        assert_eq!(op_count(&env, op), 3);
    });
}

#[test]
fn reset_clears_all_counts() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let op = symbol_short!("load");

    env.as_contract(&contract_id, || {
        record_op(&env, op.clone());
        reset_profile(&env);
        assert_eq!(op_count(&env, op), 0);
        assert!(profile_report(&env).is_empty());
    });
}

#[test]
fn hot_ops_filters_by_threshold() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let hot = symbol_short!("hot");
    let cold = symbol_short!("cold");

    env.as_contract(&contract_id, || {
        record_op(&env, hot.clone());
        record_op(&env, hot.clone());
        record_op(&env, cold.clone());

        let report = profile_report(&env);
        let hits = hot_ops(&env, &report, 2);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits.get(0), Some(hot));
    });
}
