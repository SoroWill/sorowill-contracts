#![cfg(test)]

//! Tests for the assertion/coverage harness (#931).

use soroban_sdk::{symbol_short, Env};

use crate::{
    contract_test_framework::{coverage_count, record_coverage, run_checks, summarize},
    WillContract,
};

#[test]
fn run_checks_reports_pass_and_fail() {
    let env = Env::default();
    let results = run_checks(&env, &[("a", true), ("b", false)]);
    assert_eq!(results.len(), 2);
    assert!(results.get(0).unwrap().passed);
    assert!(!results.get(1).unwrap().passed);
}

#[test]
fn summarize_counts_totals() {
    let env = Env::default();
    let results = run_checks(&env, &[("a", true), ("b", false), ("c", true)]);
    let report = summarize(&results);
    assert_eq!(report.total, 3);
    assert_eq!(report.passed, 2);
    assert_eq!(report.failed, 1);
}

#[test]
fn coverage_is_tracked_per_feature() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let feature = symbol_short!("diff");

    env.as_contract(&contract_id, || {
        assert_eq!(coverage_count(&env, feature.clone()), 0);
        record_coverage(&env, feature.clone());
        record_coverage(&env, feature.clone());
        assert_eq!(coverage_count(&env, feature), 2);
    });
}
