//! A minimal in-contract assertion/coverage harness (#931).
//!
//! A Soroban contract can't host a real test *runner* process — tests are
//! run by `cargo test` against the compiled contract, not by the contract
//! itself. What this module provides instead is the on-chain-usable half of
//! "a testing framework": a tiny assertion library contract code (or its
//! own tests) can use to collect named pass/fail results into a report, and
//! a persistent coverage counter that test code can tick as it exercises
//! features, so `coverage_report` can answer "which named features has this
//! deployment's test suite actually touched?".

use soroban_sdk::{Env, Map, String, Symbol, Vec};

/// One named assertion result.
#[soroban_sdk::contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assertion {
    pub name: String,
    pub passed: bool,
}

/// Aggregate pass/fail counts over a set of assertions.
#[soroban_sdk::contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestReport {
    pub total: u32,
    pub passed: u32,
    pub failed: u32,
}

/// Runs `checks` (name, condition) and returns one [`Assertion`] per check,
/// in input order.
pub fn run_checks(env: &Env, checks: &[(&str, bool)]) -> Vec<Assertion> {
    let mut results = Vec::new(env);
    for (name, passed) in checks {
        results.push_back(Assertion {
            name: String::from_str(env, name),
            passed: *passed,
        });
    }
    results
}

/// Summarizes a list of assertions into pass/fail totals.
pub fn summarize(assertions: &Vec<Assertion>) -> TestReport {
    let total = assertions.len();
    let mut passed = 0u32;
    for a in assertions.iter() {
        if a.passed {
            passed += 1;
        }
    }
    TestReport {
        total,
        passed,
        failed: total - passed,
    }
}

/// Private storage key for the coverage counters map.
#[soroban_sdk::contracttype]
enum CoverageKey {
    Counters,
}

/// Records one exercise of `feature`, incrementing its coverage counter.
pub fn record_coverage(env: &Env, feature: Symbol) {
    let mut counters: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&CoverageKey::Counters)
        .unwrap_or(Map::new(env));
    let count = counters.get(feature.clone()).unwrap_or(0);
    counters.set(feature, count + 1);
    env.storage()
        .temporary()
        .set(&CoverageKey::Counters, &counters);
}

/// Returns how many times `feature` has been recorded via
/// [`record_coverage`].
pub fn coverage_count(env: &Env, feature: Symbol) -> u32 {
    let counters: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&CoverageKey::Counters)
        .unwrap_or(Map::new(env));
    counters.get(feature).unwrap_or(0)
}

/// Returns every feature recorded so far, each paired with its coverage
/// count, in map iteration order.
pub fn coverage_report(env: &Env) -> Map<Symbol, u32> {
    env.storage()
        .temporary()
        .get(&CoverageKey::Counters)
        .unwrap_or(Map::new(env))
}
