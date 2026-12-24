//! Lightweight performance benchmarking for contract operations (#932).
//!
//! There's no wall-clock inside a Soroban contract, so "performance" here is
//! measured the way the network itself bills it: in ledgers elapsed between
//! a `start` and `end` call. That's coarse (ledger close time varies), but
//! it's the only consistent, deterministic unit available on-chain, and it's
//! enough to compare the relative cost of two operations across runs.

use soroban_sdk::{Env, Map, Symbol};

/// Private storage key for in-flight and completed benchmark data.
#[soroban_sdk::contracttype]
enum BenchmarkKey {
    StartedAt(Symbol),
    Results,
}

/// Marks the start of a named benchmark, recording the current ledger
/// sequence.
pub fn start_benchmark(env: &Env, name: Symbol) {
    env.storage()
        .temporary()
        .set(&BenchmarkKey::StartedAt(name), &env.ledger().sequence());
}

/// Marks the end of a named benchmark, recording the number of ledgers
/// elapsed since [`start_benchmark`] was called for it, and returns that
/// elapsed count. Returns `0` if the benchmark was never started.
pub fn end_benchmark(env: &Env, name: Symbol) -> u32 {
    let started: u32 = env
        .storage()
        .temporary()
        .get(&BenchmarkKey::StartedAt(name.clone()))
        .unwrap_or(env.ledger().sequence());
    let elapsed = env.ledger().sequence().saturating_sub(started);

    let mut results: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&BenchmarkKey::Results)
        .unwrap_or(Map::new(env));
    results.set(name, elapsed);
    env.storage()
        .temporary()
        .set(&BenchmarkKey::Results, &results);

    elapsed
}

/// Returns the recorded elapsed-ledger count for a completed benchmark, or
/// `None` if it was never run.
pub fn benchmark_result(env: &Env, name: Symbol) -> Option<u32> {
    let results: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&BenchmarkKey::Results)
        .unwrap_or(Map::new(env));
    results.get(name)
}

/// Returns every completed benchmark's name and elapsed-ledger count.
pub fn list_benchmarks(env: &Env) -> Map<Symbol, u32> {
    env.storage()
        .temporary()
        .get(&BenchmarkKey::Results)
        .unwrap_or(Map::new(env))
}

/// Compares two completed benchmarks, returning `a`'s elapsed count minus
/// `b`'s (negative means `a` was faster). Missing results are treated as 0.
pub fn compare_benchmarks(env: &Env, a: Symbol, b: Symbol) -> i64 {
    let a_elapsed = benchmark_result(env, a).unwrap_or(0) as i64;
    let b_elapsed = benchmark_result(env, b).unwrap_or(0) as i64;
    a_elapsed - b_elapsed
}
