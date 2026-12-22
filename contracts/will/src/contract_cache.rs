//! Read-through cache for `Will` records (issue #967).
//!
//! Soroban invocations are short-lived, so a cache only pays off within a
//! single invocation (e.g. a batch entry point that loads the same will more
//! than once) or across invocations when the cached entry is explicitly
//! persisted. This module implements both halves:
//!
//! * **Policies** — [`CachePolicy`] decides whether a will is eligible to be
//!   cached at all (terminal wills are never cached: they cannot change, but
//!   they also cannot be invalidated by a later write, so caching them would
//!   only pin stale data after archival) and how long a cached entry stays
//!   valid, measured in ledgers.
//! * **Invalidation** — [`invalidate`] drops a will's cached entry. Every
//!   write path that mutates or removes a will calls it, so a cached read can
//!   never outlive the record it mirrors.
//! * **Hit-rate tracking** — [`CacheStats`] counts hits, misses and
//!   invalidations so operators can see whether the cache is earning its
//!   storage rent.
//!
//! The cache is a *read-through* cache: [`load_will`] consults the cache
//! first, falls back to [`crate::storage::load_will`] on a miss, and populates
//! the cache on the way back. Callers never write to the cache directly.

use soroban_sdk::{contracttype, Env};

use crate::errors::WillError;
use crate::storage;
use crate::types::{Will, WillStatus};

/// How long a cached will stays valid, in ledgers.
///
/// A cached entry is stamped with the ledger sequence at which it was
/// populated; once `env.ledger().sequence()` moves past `stamp + ttl` the
/// entry is treated as a miss and re-read from persistent storage.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CachePolicy {
    /// Whether reads of this will may be served from the cache.
    pub enabled: bool,
    /// Ledgers a populated entry remains valid for.
    pub ttl_ledgers: u32,
}

impl CachePolicy {
    /// Default policy: caching on, entries valid for 100 ledgers.
    pub const DEFAULT: CachePolicy = CachePolicy {
        enabled: true,
        ttl_ledgers: 100,
    };

    /// Policy for a will in `status`.
    ///
    /// Terminal wills (`Released`, `Cancelled`) are never cached: they are
    /// immutable, so a cache entry could never be invalidated by a write and
    /// would keep serving a will that `archive_will` has since removed.
    pub fn for_status(status: &WillStatus) -> CachePolicy {
        match status {
            WillStatus::Released | WillStatus::Cancelled => CachePolicy {
                enabled: false,
                ttl_ledgers: 0,
            },
            _ => CachePolicy::DEFAULT,
        }
    }

    /// `true` iff an entry stamped at `stamped_at` is still fresh at
    /// `now_ledger`.
    pub fn is_fresh(&self, stamped_at: u32, now_ledger: u32) -> bool {
        self.enabled && now_ledger.saturating_sub(stamped_at) < self.ttl_ledgers
    }
}

/// A cached will plus the ledger sequence at which it was populated.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CacheEntry {
    pub will: Will,
    pub stamped_at: u32,
}

/// Hit/miss/invalidation counters for the cache.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub invalidations: u64,
}

impl CacheStats {
    /// Hit rate in basis points (0..=10_000), or `0` when nothing has been
    /// looked up yet.
    pub fn hit_rate_bps(&self) -> u32 {
        let total = self.hits.saturating_add(self.misses);
        if total == 0 {
            return 0;
        }
        ((self.hits as u128 * 10_000) / total as u128) as u32
    }
}

#[contracttype]
enum CacheKey {
    Entry(u64),
    Stats,
    Policy,
    Index,
}

/// Returns the active cache policy, defaulting to [`CachePolicy::DEFAULT`].
pub fn policy(env: &Env) -> CachePolicy {
    env.storage()
        .persistent()
        .get(&CacheKey::Policy)
        .unwrap_or(CachePolicy::DEFAULT)
}

/// Overrides the cache policy (issue #968).
///
/// `ttl_ledgers == 0` or `enabled == false` disables memoization entirely:
/// [`load_will`] then always reads through to persistent storage. Changing the
/// policy drops every cached entry so entries stamped under the previous TTL
/// can never be served under the new one.
pub fn set_policy(env: &Env, policy: &CachePolicy) {
    env.storage().persistent().set(&CacheKey::Policy, policy);
    env.storage()
        .persistent()
        .extend_ttl(&CacheKey::Policy, 100, 100_000);
    clear(env);
}

/// Drops every cached entry, leaving the counters untouched.
///
/// Used when the policy changes: entries stamped under the old TTL must not
/// survive into the new one.
pub fn clear(env: &Env) {
    let mut ids: soroban_sdk::Vec<u64> = env
        .storage()
        .persistent()
        .get(&CacheKey::Index)
        .unwrap_or_else(|| soroban_sdk::Vec::new(env));
    for id in ids.iter() {
        env.storage().persistent().remove(&CacheKey::Entry(id));
    }
    ids = soroban_sdk::Vec::new(env);
    env.storage().persistent().set(&CacheKey::Index, &ids);
}

fn read_stats(env: &Env) -> CacheStats {
    env.storage()
        .persistent()
        .get(&CacheKey::Stats)
        .unwrap_or(CacheStats {
            hits: 0,
            misses: 0,
            invalidations: 0,
        })
}

fn write_stats(env: &Env, stats: &CacheStats) {
    env.storage().persistent().set(&CacheKey::Stats, stats);
}

/// Returns the cache's hit/miss/invalidation counters.
pub fn stats(env: &Env) -> CacheStats {
    read_stats(env)
}

/// Drops `will_id`'s cached entry and counts the invalidation.
///
/// Called by every write path that mutates or removes a will. Removing an
/// entry that is not present is a no-op for storage but still counts, so the
/// counter reflects how often writers had to defend against a stale read.
pub fn invalidate(env: &Env, will_id: u64) {
    env.storage()
        .persistent()
        .remove(&CacheKey::Entry(will_id));
    let mut stats = read_stats(env);
    stats.invalidations = stats.invalidations.saturating_add(1);
    write_stats(env, &stats);
}

/// Drops every cached entry for `will_id` without touching the counters.
///
/// Used by paths that remove a will outright (archival), where counting an
/// invalidation would overstate how often the cache was actually populated.
pub fn purge(env: &Env, will_id: u64) {
    env.storage()
        .persistent()
        .remove(&CacheKey::Entry(will_id));
}

/// Read-through load of `will_id`.
///
/// Serves a fresh cached entry when one exists, otherwise falls back to
/// [`storage::load_will`] and populates the cache when the policy allows it.
pub fn load_will(env: &Env, will_id: u64) -> Result<Will, WillError> {
    let now = env.ledger().sequence();
    let mut stats = read_stats(env);
    let configured = policy(env);

    if configured.enabled {
        if let Some(entry) = env
            .storage()
            .persistent()
            .get::<_, CacheEntry>(&CacheKey::Entry(will_id))
        {
            let policy = CachePolicy::for_status(&entry.will.status);
            if policy.enabled
                && configured.is_fresh(entry.stamped_at, now)
                && policy.is_fresh(entry.stamped_at, now)
            {
                stats.hits = stats.hits.saturating_add(1);
                write_stats(env, &stats);
                return Ok(entry.will);
            }
            env.storage()
                .persistent()
                .remove(&CacheKey::Entry(will_id));
        }
    }

    stats.misses = stats.misses.saturating_add(1);
    write_stats(env, &stats);

    let will = storage::load_will(env, will_id)?;
    let policy = CachePolicy::for_status(&will.status);
    if configured.enabled && policy.enabled {
        env.storage().persistent().set(
            &CacheKey::Entry(will_id),
            &CacheEntry {
                will: will.clone(),
                stamped_at: now,
            },
        );
        let mut ids: soroban_sdk::Vec<u64> = env
            .storage()
            .persistent()
            .get(&CacheKey::Index)
            .unwrap_or_else(|| soroban_sdk::Vec::new(env));
        if !ids.contains(will_id) {
            ids.push_back(will_id);
            env.storage().persistent().set(&CacheKey::Index, &ids);
        }
    }
    Ok(will)
}
