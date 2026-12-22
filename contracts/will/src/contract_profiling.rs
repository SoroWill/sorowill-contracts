//! Operation-frequency profiling for contract execution (#933).
//!
//! A real CPU/memory profiler isn't something contract code can run on
//! itself from inside the VM. What *is* available and useful on-chain is
//! counting how often named operations occur during execution, which is
//! exactly the kind of "where is this contract spending its calls" signal
//! a profiler is for — so that's what this module tracks.

use soroban_sdk::{Env, Map, Symbol, Vec};

/// Private storage key for the operation-count map.
#[soroban_sdk::contracttype]
enum ProfileKey {
    Counts,
}

/// Records one occurrence of `op`.
pub fn record_op(env: &Env, op: Symbol) {
    let mut counts: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&ProfileKey::Counts)
        .unwrap_or(Map::new(env));
    let count = counts.get(op.clone()).unwrap_or(0);
    counts.set(op, count + 1);
    env.storage().temporary().set(&ProfileKey::Counts, &counts);
}

/// Returns how many times `op` has been recorded.
pub fn op_count(env: &Env, op: Symbol) -> u32 {
    let counts: Map<Symbol, u32> = env
        .storage()
        .temporary()
        .get(&ProfileKey::Counts)
        .unwrap_or(Map::new(env));
    counts.get(op).unwrap_or(0)
}

/// Clears all recorded operation counts, starting a fresh profiling window.
pub fn reset_profile(env: &Env) {
    env.storage().temporary().remove(&ProfileKey::Counts);
}

/// Returns every recorded operation and its count.
pub fn profile_report(env: &Env) -> Map<Symbol, u32> {
    env.storage()
        .temporary()
        .get(&ProfileKey::Counts)
        .unwrap_or(Map::new(env))
}

/// Analysis helper: returns the operations in `report` whose count meets or
/// exceeds `threshold`, i.e. the hot paths worth looking at first.
pub fn hot_ops(env: &Env, report: &Map<Symbol, u32>, threshold: u32) -> Vec<Symbol> {
    let mut hot = Vec::new(env);
    for (op, count) in report.iter() {
        if count >= threshold {
            hot.push_back(op);
        }
    }
    hot
}
