//! Performance monitoring (#882) and gas analysis utilities (#881).
use crate::{
    storage, Will, WillContract, WillContractArgs, WillContractClient, WillStatus,
    MAX_RELEASE_PAYOUTS,
};
use soroban_sdk::{contractimpl, contracttype, Env};

#[contracttype]
#[derive(Clone)]
enum PerfKey {
    Counter(u32),
    Threshold,
}

/// Tracked operations. Counters only persist for successful invocations
/// (a failed call rolls back all writes).
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Op {
    Create = 0,
    CheckIn = 1,
    Trigger = 2,
    Release = 3,
    Cancel = 4,
}

pub const DEFAULT_ALERT_THRESHOLD: u32 = 100;

pub fn record(env: &Env, op: Op) {
    let key = PerfKey::Counter(op as u32);
    let n: u64 = env.storage().instance().get(&key).unwrap_or(0);
    env.storage().instance().set(&key, &n.saturating_add(1));
}

pub fn count(env: &Env, op: Op) -> u64 {
    env.storage()
        .instance()
        .get(&PerfKey::Counter(op as u32))
        .unwrap_or(0)
}

pub fn threshold(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&PerfKey::Threshold)
        .unwrap_or(DEFAULT_ALERT_THRESHOLD)
}

pub fn set_threshold(env: &Env, t: u32) {
    env.storage().instance().set(&PerfKey::Threshold, &t);
}

/// Dashboard data for off-chain monitors.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PerfDashboard {
    pub creates: u64,
    pub check_ins: u64,
    pub triggers: u64,
    pub releases: u64,
    pub cancels: u64,
    /// Wills currently triggered and awaiting release.
    pub triggered_backlog: u32,
    pub alert_threshold: u32,
    /// True when `triggered_backlog` exceeds `alert_threshold`.
    pub alert: bool,
}

/// Gas analysis for a will's release.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GasEstimate {
    /// Upper bound on token transfers made by `release_inheritance`
    /// (beneficiaries x tokens with a non-zero balance).
    pub payout_transfers: u32,
    pub max_payouts: u32,
    /// True when the release fits within the per-call payout cap.
    pub within_limit: bool,
}

pub fn estimate_release(will: &Will) -> GasEstimate {
    let mut tokens = 0u32;
    for (_, bal) in will.balances.iter() {
        if bal > 0 {
            tokens += 1;
        }
    }
    let payouts = if will.status == WillStatus::Released {
        0
    } else {
        will.beneficiaries.len().saturating_mul(tokens)
    };
    GasEstimate {
        payout_transfers: payouts,
        max_payouts: MAX_RELEASE_PAYOUTS,
        within_limit: payouts <= MAX_RELEASE_PAYOUTS,
    }
}

#[contractimpl]
impl WillContract {
    /// Admin-only: sets the `triggered_backlog` alert threshold (#882).
    pub fn set_alert_threshold(env: Env, t: u32) {
        crate::access::require_admin(&env);
        set_threshold(&env, t);
    }

    /// Returns live operation counters, the current triggered-will backlog,
    /// and whether it exceeds the configured alert threshold (#882).
    pub fn get_performance_dashboard(env: Env) -> PerfDashboard {
        let triggered_backlog = storage::get_triggered_wills(&env).len();
        let alert_threshold = threshold(&env);
        PerfDashboard {
            creates: count(&env, Op::Create),
            check_ins: count(&env, Op::CheckIn),
            triggers: count(&env, Op::Trigger),
            releases: count(&env, Op::Release),
            cancels: count(&env, Op::Cancel),
            triggered_backlog,
            alert_threshold,
            alert: triggered_backlog > alert_threshold,
        }
    }

    /// Estimates the token-transfer cost of releasing `will_id` (#881).
    pub fn estimate_release_cost(env: Env, will_id: u64) -> GasEstimate {
        let will = crate::load_will(&env, will_id);
        estimate_release(&will)
    }
}
