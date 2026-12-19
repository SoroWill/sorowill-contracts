//! State verification (#884) and health monitoring (#883).
use crate::{migration::CURRENT_SCHEMA_VERSION, Will, WillStatus};
use soroban_sdk::{contracttype, symbol_short, Env, Symbol, Vec};

/// Result of verifying a single will's stored state.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StateVerification {
    pub will_id: u64,
    /// True when `issues` is empty.
    pub ok: bool,
    /// Short symbols naming each violated consistency rule.
    pub issues: Vec<Symbol>,
}

/// Overall contract health level.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HealthStatus {
    Healthy,
    /// Bookkeeping drift detected; `repair_protocol_stats` is required.
    Degraded,
}

/// Snapshot returned by `health_check`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HealthReport {
    pub contract_version: u32,
    pub status: HealthStatus,
    pub active_will_count: u64,
    pub stats_consistent: bool,
    /// True when monitors should raise an alert (any non-healthy status).
    pub alert: bool,
}

/// Checks the internal consistency rules of `will`.
pub fn verify(env: &Env, will: &Will) -> StateVerification {
    let mut issues = Vec::new(env);
    if will.balance < 0 {
        issues.push_back(symbol_short!("NEG_BAL"));
    }
    for (_, bal) in will.balances.iter() {
        if bal < 0 {
            issues.push_back(symbol_short!("NEG_TOK"));
            break;
        }
    }
    if let Some(mirror) = will.balances.get(will.token.clone()) {
        if mirror != will.balance {
            issues.push_back(symbol_short!("MIRROR"));
        }
    }
    if will.status == WillStatus::Cancelled && will.balance != 0 {
        issues.push_back(symbol_short!("CANC_BAL"));
    }
    if will.status == WillStatus::Triggered && will.trigger_time.is_none() {
        issues.push_back(symbol_short!("NO_TRIG"));
    }
    if will.schema_version > CURRENT_SCHEMA_VERSION {
        issues.push_back(symbol_short!("SCHEMA"));
    }
    StateVerification {
        will_id: will.id,
        ok: issues.is_empty(),
        issues,
    }
}
