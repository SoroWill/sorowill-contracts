//! Contract-wide and per-address rate limiting (#962).
//!
//! Complements the per-address `guards::enforce_rate_limit` with a
//! contract-wide operation counter and an explicit reset mechanism.
use crate::WillError;
use soroban_sdk::{contracttype, panic_with_error, Address, Env};

/// Rate limit rules: at most `max_ops` operations per `window_secs` for the
/// whole contract, and at most `per_address_max_ops` per `window_secs` for a
/// single address. A zero cap disables that rule.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RateLimitRules {
    pub max_ops: u32,
    pub per_address_max_ops: u32,
    pub window_secs: u64,
}

#[contracttype]
#[derive(Clone)]
enum RateLimitKey {
    Rules,
    ContractCounter,
    AddressCounter(Address),
}

/// Default rules: 100 operations per 60-second window, 20 per address.
pub fn default_rules() -> RateLimitRules {
    RateLimitRules {
        max_ops: 100,
        per_address_max_ops: 20,
        window_secs: 60,
    }
}

pub fn rules(env: &Env) -> RateLimitRules {
    env.storage()
        .instance()
        .get(&RateLimitKey::Rules)
        .unwrap_or_else(default_rules)
}

pub fn set_rules(env: &Env, rules: RateLimitRules) {
    env.storage().instance().set(&RateLimitKey::Rules, &rules);
}

/// Current contract-wide operation count for the active window.
pub fn contract_count(env: &Env) -> u32 {
    let now = env.ledger().timestamp();
    let (start, count): (u64, u32) = env
        .storage()
        .instance()
        .get(&RateLimitKey::ContractCounter)
        .unwrap_or((now, 0));
    if now.saturating_sub(start) >= rules(env).window_secs {
        0
    } else {
        count
    }
}

/// Current operation count for `who` in the active window.
pub fn address_count(env: &Env, who: &Address) -> u32 {
    let now = env.ledger().timestamp();
    let (start, count): (u64, u32) = env
        .storage()
        .temporary()
        .get(&RateLimitKey::AddressCounter(who.clone()))
        .unwrap_or((now, 0));
    if now.saturating_sub(start) >= rules(env).window_secs {
        0
    } else {
        count
    }
}

/// Enforces the rules and counts one operation for `who`.
/// Panics `RateLimitExceeded` when either cap is reached.
pub fn enforce(env: &Env, who: &Address) {
    let r = rules(env);
    let now = env.ledger().timestamp();

    if r.max_ops > 0 {
        let (start, count): (u64, u32) = env
            .storage()
            .instance()
            .get(&RateLimitKey::ContractCounter)
            .unwrap_or((now, 0));
        let (start, count) = if now.saturating_sub(start) >= r.window_secs {
            (now, 0)
        } else {
            (start, count)
        };
        if count >= r.max_ops {
            panic_with_error!(env, WillError::RateLimitExceeded);
        }
        env.storage()
            .instance()
            .set(&RateLimitKey::ContractCounter, &(start, count + 1));
    }

    if r.per_address_max_ops > 0 {
        let key = RateLimitKey::AddressCounter(who.clone());
        let (start, count): (u64, u32) = env.storage().temporary().get(&key).unwrap_or((now, 0));
        let (start, count) = if now.saturating_sub(start) >= r.window_secs {
            (now, 0)
        } else {
            (start, count)
        };
        if count >= r.per_address_max_ops {
            panic_with_error!(env, WillError::RateLimitExceeded);
        }
        env.storage().temporary().set(&key, &(start, count + 1));
        let ttl = (r.window_secs / 5).min(u32::MAX as u64) as u32 + 1;
        env.storage().temporary().extend_ttl(&key, ttl, ttl);
    }
}

/// Resets the contract-wide counter and, when supplied, the per-address
/// counter for `who`.
pub fn reset(env: &Env, who: Option<Address>) {
    env.storage()
        .instance()
        .remove(&RateLimitKey::ContractCounter);
    if let Some(who) = who {
        env.storage()
            .temporary()
            .remove(&RateLimitKey::AddressCounter(who));
    }
}
