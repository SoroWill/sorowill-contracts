//! Contract operation throttling (#964).
//!
//! Per-caller sliding-window rate limiting for the hot entry points, with
//! backpressure (a caller that exceeds its budget is rejected with
//! [`WillError::Throttled`] instead of being allowed to starve the contract)
//! and fairness (every caller gets its own independent budget, so one noisy
//! caller can never consume another caller's allowance).
//!
//! The window is measured in ledger seconds, which consensus sets, so the
//! throttle behaves identically on every node and cannot be gamed by block
//! production timing.

use soroban_sdk::{panic_with_error, Address, Env, Vec};

use crate::errors::WillError;

/// Length of the throttling window, in ledger seconds.
pub const THROTTLE_WINDOW_SECONDS: u64 = 60;

/// Maximum number of throttled operations a single caller may perform inside
/// one [`THROTTLE_WINDOW_SECONDS`] window.
pub const MAX_OPS_PER_WINDOW: u32 = 20;

/// Storage key prefix for a caller's throttle record.
const THROTTLE_KEY: soroban_sdk::Symbol = soroban_sdk::symbol_short!("throttle");

/// Per-caller record of the timestamps of recent operations inside the window.
fn load(env: &Env, caller: &Address) -> Vec<u64> {
    env.storage()
        .temporary()
        .get(&(THROTTLE_KEY, caller.clone()))
        .unwrap_or_else(|| Vec::new(env))
}

fn save(env: &Env, caller: &Address, stamps: &Vec<u64>) {
    env.storage()
        .temporary()
        .set(&(THROTTLE_KEY, caller.clone()), stamps);
}

/// Records one operation for `caller`, panicking with
/// [`WillError::Throttled`] when the caller has already used its budget for
/// the current window.
///
/// Fairness: the budget is keyed by `caller`, so each caller's allowance is
/// independent of every other caller's traffic. Backpressure: once the budget
/// is exhausted the call is rejected outright rather than queued, so the
/// contract's own resources stay bounded under load.
pub fn enforce(env: &Env, caller: &Address) {
    let now = env.ledger().timestamp();
    let window_start = now.saturating_sub(THROTTLE_WINDOW_SECONDS);

    let previous = load(env, caller);
    let mut recent: Vec<u64> = Vec::new(env);
    for stamp in previous.iter() {
        // Drop entries that have aged out of the sliding window.
        if stamp > window_start {
            recent.push_back(stamp);
        }
    }

    if recent.len() >= MAX_OPS_PER_WINDOW {
        panic_with_error!(env, WillError::Throttled);
    }

    recent.push_back(now);
    save(env, caller, &recent);
}

/// Number of operations `caller` has recorded inside the current window.
/// Exposed for observability and tests.
pub fn remaining(env: &Env, caller: &Address) -> u32 {
    let now = env.ledger().timestamp();
    let window_start = now.saturating_sub(THROTTLE_WINDOW_SECONDS);
    let mut used: u32 = 0;
    for stamp in load(env, caller).iter() {
        if stamp > window_start {
            used += 1;
        }
    }
    MAX_OPS_PER_WINDOW.saturating_sub(used)
}
