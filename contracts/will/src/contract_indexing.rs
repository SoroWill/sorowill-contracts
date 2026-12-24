//! Secondary indexes over stored wills for fast lookup (#969).
//!
//! The contract's primary lookup paths are the per-address reverse indexes
//! maintained by `storage.rs` (`OwnerWills`, `BeneficiaryWills`) and the
//! global `TriggeredWills` set. None of them answers "which wills hold this
//! token?" or "which wills are in this status?" without scanning every will
//! record and deserialising each one — a query whose cost grows with the
//! number of wills ever created, not with the size of the answer.
//!
//! This module adds two secondary indexes, each a persistent `Vec<u64>` of
//! will ids kept ascending so the same cursor/pagination contract as the
//! primary indexes holds:
//!
//! - a **token index**, `TokenIndex(token)`, holding the ids of every will
//!   whose `balances` map currently carries that token;
//! - a **status index**, `StatusIndex(status_code)`, holding the ids of every
//!   will currently in that lifecycle status.
//!
//! # Index creation
//!
//! [`build_index`] scans the allocated id space once and writes both indexes
//! from the stored will records; [`index_will`] adds a single will to them
//! incrementally. Both keep the vectors ascending, so reads can page them
//! with `storage::paginate_ids`.
//!
//! # Query optimisation
//!
//! [`lookup_by_token`] / [`lookup_by_status`] return a bounded page of ids
//! from the index entry alone: one storage read plus a bounded slice,
//! instead of one deserialising read per allocated will id. Reads of the
//! token index also self-heal (see *Maintenance* below), so a stale entry is
//! corrected by the first query that observes it.
//!
//! # Maintenance
//!
//! The status dimension has a fixed, enumerable key set (the six lifecycle
//! statuses), so [`build_index`] rewrites every status index from scratch and
//! [`verify_index`] can compare them exhaustively against storage. Token
//! keys are derived from caller-supplied addresses and therefore cannot be
//! enumerated on-chain; the module instead (a) prunes ids whose will no
//! longer holds the token whenever it reads a token index entry, and (b)
//! reports drift for the entries reachable through currently stored wills.
//! [`build_index`] is idempotent and safe to re-run after churn — it is the
//! recomputation-and-repair counterpart of the incremental `index_will` /
//! [`unindex_will`] pair, mirroring how `audit_protocol_stats` relates to
//! the incrementally maintained `ProtocolStats`.

use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::storage;
use crate::types::{Will, WillStatus};

/// Storage keys for the secondary indexes and the rebuild bookkeeping entry.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
enum IndexKey {
    /// Token address -> ids of wills whose `balances` map holds that token.
    Token(Address),
    /// Lifecycle status code -> ids of wills currently in that status.
    Status(u32),
    /// Bookkeeping entry written by [`build_index`].
    Meta,
}

/// Summary of the last (or latest requested) index rebuild.
#[contracttype]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct IndexStats {
    /// Number of stored wills the index covers.
    pub wills_indexed: u32,
    /// Number of distinct token index entries written.
    pub token_entries: u32,
    /// Number of status index entries holding at least one id.
    pub status_entries: u32,
    /// Ledger timestamp of the rebuild that wrote this record.
    pub rebuilt_at: u64,
}

/// A single detected divergence between the secondary indexes and storage.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum IndexDrift {
    /// A stored will is missing from the token index of a token it holds.
    MissingFromTokenIndex(u64),
    /// A stored will is missing from the status index of its own status.
    MissingFromStatusIndex(u64),
    /// A token index entry names a will that is gone or no longer holds
    /// that token.
    StaleTokenEntry(u64),
    /// A status index entry names a will that is gone or no longer carries
    /// that status.
    StaleStatusEntry(u64),
}

// TTL policy mirrors `storage.rs`'s persistent-entry lifecycle constants
// (day-denominated windows expressed in 5-second ledgers). They are
// restated here because the storage module's own constants are private.
const DAY_IN_LEDGERS: u32 = 17_280;
const LIFETIME_THRESHOLD: u32 = DAY_IN_LEDGERS * 30;
const BUMP_AMOUNT: u32 = DAY_IN_LEDGERS * 60;

/// Number of lifecycle statuses, i.e. the size of the enumerable status key
/// set. Keep in sync with [`WillStatus`].
pub const STATUS_CODE_COUNT: u32 = 6;

/// Maps a lifecycle status to its stable numeric index code.
///
/// The codes follow the declaration order of [`WillStatus`]
/// (`PendingConfirmation = 0` .. `Settled = 5`) so the status index can use
/// them directly as keys. Sorting and filtering (#971, #972) reuse the same
/// mapping to order and compare wills by lifecycle stage.
pub fn status_code(status: &WillStatus) -> u32 {
    match status {
        WillStatus::PendingConfirmation => 0,
        WillStatus::Active => 1,
        WillStatus::Triggered => 2,
        WillStatus::Released => 3,
        WillStatus::Cancelled => 4,
        WillStatus::Settled => 5,
    }
}

/// Maps a status index key's code back to the lifecycle status it denotes.
/// Returns `None` for a code outside the enumerable set.
pub fn status_of_code(code: u32) -> Option<WillStatus> {
    match code {
        0 => Some(WillStatus::PendingConfirmation),
        1 => Some(WillStatus::Active),
        2 => Some(WillStatus::Triggered),
        3 => Some(WillStatus::Released),
        4 => Some(WillStatus::Cancelled),
        5 => Some(WillStatus::Settled),
        _ => None,
    }
}

fn load_ids(env: &Env, key: &IndexKey) -> Vec<u64> {
    env.storage()
        .persistent()
        .get(key)
        .unwrap_or_else(|| Vec::new(env))
}

fn save_ids(env: &Env, key: &IndexKey, ids: &Vec<u64>) {
    env.storage().persistent().set(key, ids);
    env.storage()
        .persistent()
        .extend_ttl(key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Inserts `will_id` into the ascending id vector stored at `key`, skipping
/// the write when the id is already present (mirroring `storage::index_push`:
/// a no-op write buys nothing and only costs rent).
fn insert_sorted(env: &Env, key: &IndexKey, will_id: u64) {
    let mut ids = load_ids(env, key);
    if ids.contains(will_id) {
        return;
    }
    let mut at = ids.len();
    for (position, id) in ids.iter().enumerate() {
        if id > will_id {
            at = position as u32;
            break;
        }
    }
    // `insert` keeps every later id in place, so the vector stays ascending
    // and cursor-based pagination never skips or repeats an entry.
    ids.insert(at, will_id);
    save_ids(env, key, &ids);
}

/// Removes `will_id` from the ascending id vector stored at `key`, using
/// order-preserving removal so the pagination invariant survives.
fn remove_id(env: &Env, key: &IndexKey, will_id: u64) {
    let mut ids = load_ids(env, key);
    if let Some(index) = ids.first_index_of(will_id) {
        ids.remove_unchecked(index);
        save_ids(env, key, &ids);
    }
}

fn token_key(token: &Address) -> IndexKey {
    IndexKey::Token(token.clone())
}

fn status_key(status: &WillStatus) -> IndexKey {
    IndexKey::Status(status_code(status))
}

/// Adds `will` to both secondary indexes: one token entry per token in its
/// `balances` map, plus its status entry.
///
/// Incremental counterpart of [`build_index`]; call it when a will is created
/// or gains a token it did not hold before. Status changes are cheaper to
/// leave to [`build_index`] / [`reindex_status`], which handle the removal
/// from the old status entry in the same pass.
pub fn index_will(env: &Env, will: &Will) {
    for (token, _) in will.balances.iter() {
        insert_sorted(env, &token_key(&token), will.id);
    }
    insert_sorted(env, &status_key(&will.status), will.id);
}

/// Removes `will` from every secondary index entry it currently occupies.
///
/// Call it when a will leaves storage entirely (archival) or drops a token
/// from its `balances` map. Terminal-status transitions do not need it:
/// [`build_index`] rewrites the status dimension wholesale.
pub fn unindex_will(env: &Env, will: &Will) {
    for (token, _) in will.balances.iter() {
        remove_id(env, &token_key(&token), will.id);
    }
    // The will's *current* status entry is the one we can always derive;
    // entries left under other statuses are pruned by `prune_status_indexes`
    // during the next rebuild or verify pass.
    remove_id(env, &status_key(&will.status), will.id);
    for code in 0..STATUS_CODE_COUNT {
        let key = IndexKey::Status(code);
        let mut ids = load_ids(env, &key);
        if let Some(index) = ids.first_index_of(will.id) {
            ids.remove_unchecked(index);
            save_ids(env, &key, &ids);
        }
    }
}

/// Rewrites both secondary indexes from the stored will records and records
/// the rebuild in the index metadata entry.
///
/// Idempotent: running it twice produces byte-identical index entries. Wills
/// whose id no longer resolves (archived ids, rolled-back allocations) are
/// skipped, which is what clears stale entries from the status dimension.
///
/// Returns (and persists) the [`IndexStats`] describing the rebuild.
pub fn build_index(env: &Env) -> IndexStats {
    let allocated = storage::allocated_will_ids(env);
    let now = env.ledger().timestamp();

    let mut tokens = Vec::new(env);
    let mut token_entries: u32 = 0;
    let mut status_counts = [0u32; STATUS_CODE_COUNT as usize];

    for will_id in 1..=allocated {
        let Ok(will) = storage::load_will(env, will_id) else {
            continue;
        };
        for (token, _) in will.balances.iter() {
            if !tokens.contains(token.clone()) {
                tokens.push_back(token.clone());
                token_entries += 1;
            }
            insert_sorted(env, &token_key(&token), will.id);
        }
        let code = status_code(&will.status);
        status_counts[code as usize] += 1;
    }

    // The status key set is enumerable, so every entry can be rewritten from
    // scratch: stale ids under statuses no stored will holds disappear here.
    let mut status_entries: u32 = 0;
    for code in 0..STATUS_CODE_COUNT {
        let key = IndexKey::Status(code);
        let mut ids = Vec::new(env);
        if status_counts[code as usize] > 0 {
            status_entries += 1;
            for will_id in 1..=allocated {
                let Ok(will) = storage::load_will(env, will_id) else {
                    continue;
                };
                if status_code(&will.status) == code {
                    ids.push_back(will_id);
                }
            }
        }
        save_ids(env, &key, &ids);
    }

    // Prune ids from reachable token entries whose will no longer holds the
    // token — the maintenance half of the token dimension's healing.
    for token in tokens.iter() {
        prune_token_entry(env, &token);
    }

    let wills_indexed: u32 = status_counts.iter().sum();
    let stats = IndexStats {
        wills_indexed,
        token_entries,
        status_entries,
        rebuilt_at: now,
    };
    env.storage().persistent().set(&IndexKey::Meta, &stats);
    stats
}

/// Returns the rebuild bookkeeping written by the last [`build_index`] call.
pub fn index_stats(env: &Env) -> IndexStats {
    env.storage()
        .persistent()
        .get(&IndexKey::Meta)
        .unwrap_or_default()
}

/// Drops ids from a token index entry whose will is gone or no longer holds
/// the token, persisting the pruned vector only when something was removed.
fn prune_token_entry(env: &Env, token: &Address) {
    let key = token_key(token);
    let ids = load_ids(env, &key);
    let mut kept = Vec::new(env);
    let mut changed = false;
    for id in ids.iter() {
        let holds = storage::load_will(env, id)
            .map(|will| will.balances.get(token.clone()).is_some())
            .unwrap_or(false);
        if holds {
            kept.push_back(id);
        } else {
            changed = true;
        }
    }
    if changed {
        save_ids(env, &key, &kept);
    }
}

/// Compares the secondary indexes against the stored will records and returns
/// every divergence found.
///
/// Checks performed, per stored will: presence in the token index of every
/// token it holds, and presence in its own status entry. Plus, for every
/// *reachable* index entry (all six status keys, and the token keys of
/// tokens some stored will still holds): ids whose will is gone or no longer
/// matches the entry. An empty result means the indexes agree with storage.
pub fn verify_index(env: &Env) -> Vec<IndexDrift> {
    let allocated = storage::allocated_will_ids(env);
    let mut drift = Vec::new(env);

    let mut tokens = Vec::new(env);
    for will_id in 1..=allocated {
        let Ok(will) = storage::load_will(env, will_id) else {
            continue;
        };
        for (token, _) in will.balances.iter() {
            if !tokens.contains(token.clone()) {
                tokens.push_back(token.clone());
            }
            let ids = load_ids(env, &token_key(&token));
            if !ids.contains(will.id) {
                drift.push_back(IndexDrift::MissingFromTokenIndex(will.id));
            }
        }
        let status_ids = load_ids(env, &status_key(&will.status));
        if !status_ids.contains(will.id) {
            drift.push_back(IndexDrift::MissingFromStatusIndex(will.id));
        }
    }

    for token in tokens.iter() {
        for id in load_ids(env, &token_key(&token)).iter() {
            let holds = storage::load_will(env, id)
                .map(|will| will.balances.get(token.clone()).is_some())
                .unwrap_or(false);
            if !holds {
                drift.push_back(IndexDrift::StaleTokenEntry(id));
            }
        }
    }

    for code in 0..STATUS_CODE_COUNT {
        for id in load_ids(env, &IndexKey::Status(code)).iter() {
            let matches = storage::load_will(env, id)
                .map(|will| status_code(&will.status) == code)
                .unwrap_or(false);
            if !matches {
                drift.push_back(IndexDrift::StaleStatusEntry(id));
            }
        }
    }

    drift
}

/// Moves one will's status entry from `from` to `to` — the incremental form
/// of the status dimension's maintenance, for callers that track a will's
/// previous status at the moment they transition it.
pub fn reindex_status(env: &Env, will_id: u64, from: &WillStatus, to: &WillStatus) {
    remove_id(env, &status_key(from), will_id);
    insert_sorted(env, &status_key(to), will_id);
}

/// Returns one bounded page of ids of wills whose `balances` map holds
/// `token`, reading (and, when needed, healing) the token index entry.
///
/// `cursor` is the exclusive id bound and `limit` is capped at
/// `storage::MAX_PAGE_SIZE`, matching the primary indexes' pagination
/// contract. Cost is one index-entry read plus the pruned slice, instead of
/// a deserialising read per allocated will id.
pub fn lookup_by_token(
    env: &Env,
    token: &Address,
    cursor: Option<u64>,
    limit: u32,
) -> Vec<u64> {
    prune_token_entry(env, token);
    let ids = load_ids(env, &token_key(token));
    storage::paginate_ids(env, &ids, cursor, limit)
}

/// Returns one bounded page of ids of wills currently in `status`, read from
/// the status index entry rather than a full will scan.
pub fn lookup_by_status(
    env: &Env,
    status: &WillStatus,
    cursor: Option<u64>,
    limit: u32,
) -> Vec<u64> {
    let ids = load_ids(env, &status_key(status));
    storage::paginate_ids(env, &ids, cursor, limit)
}

/// Number of wills whose `balances` map currently holds `token`, per the
/// (healed) token index entry.
pub fn count_by_token(env: &Env, token: &Address) -> u32 {
    prune_token_entry(env, token);
    load_ids(env, &token_key(token)).len()
}

/// Number of wills currently in `status`, per the status index entry.
pub fn count_by_status(env: &Env, status: &WillStatus) -> u32 {
    load_ids(env, &status_key(status)).len()
}
