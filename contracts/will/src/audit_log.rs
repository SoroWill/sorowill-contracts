//! Structured, queryable audit log for will actions (#872).
//!
//! The contract already keeps two narrow logs: `action_log` (emergency
//! actions) and `will_audit` (access-role changes, `vr_*` entrypoints). This
//! module is the general-purpose log every entrypoint can write to:
//!
//! - each [`AuditRecord`] carries a global sequence number, the will id, the
//!   ledger time and sequence, the acting address, the action name, an
//!   optional counterparty and numeric context fields (amounts, ids,
//!   periods) under short keys;
//! - every record is also published as an `audit` event, so off-chain
//!   indexers receive the full history even after on-chain eviction;
//! - storage keeps the newest [`MAX_RECORDS_PER_WILL`] records per will;
//! - queries return a will's records page by page, filter by action or
//!   actor, or fetch one record by sequence number.

use soroban_sdk::{contracttype, symbol_short, Address, Env, Map, Symbol, Vec};

use crate::storage::MAX_PAGE_SIZE;

/// Records retained on-chain per will (older ones remain in events).
pub const MAX_RECORDS_PER_WILL: u32 = 100;

#[contracttype]
#[derive(Clone)]
enum AuditKey {
    /// Global sequence counter.
    Seq,
    /// `(will_id)` -> retained sequence numbers, oldest first.
    WillIndex(u64),
    /// `(seq)` -> record.
    Record(u64),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditRecord {
    /// Global, strictly increasing sequence number (starts at 1).
    pub seq: u64,
    pub will_id: u64,
    pub timestamp: u64,
    pub ledger: u32,
    /// Authenticated caller, or `None` for permissionless calls (keepers).
    pub actor: Option<Address>,
    /// Entrypoint or action name, for example `symbol_short!("check_in")`.
    pub action: Symbol,
    /// Other party affected, such as a beneficiary or guardian.
    pub counterparty: Option<Address>,
    /// Numeric context: amounts, ids, periods, counts.
    pub context: Map<Symbol, i128>,
}

fn will_index(env: &Env, will_id: u64) -> Vec<u64> {
    env.storage()
        .persistent()
        .get(&AuditKey::WillIndex(will_id))
        .unwrap_or_else(|| Vec::new(env))
}

/// Appends a record, publishes it as an `audit` event and returns its
/// sequence number.
pub fn record(
    env: &Env,
    will_id: u64,
    actor: Option<Address>,
    action: Symbol,
    counterparty: Option<Address>,
    context: Map<Symbol, i128>,
) -> u64 {
    let seq = env
        .storage()
        .instance()
        .get::<_, u64>(&AuditKey::Seq)
        .unwrap_or(0)
        .saturating_add(1);
    env.storage().instance().set(&AuditKey::Seq, &seq);

    let entry = AuditRecord {
        seq,
        will_id,
        timestamp: env.ledger().timestamp(),
        ledger: env.ledger().sequence(),
        actor,
        action,
        counterparty,
        context,
    };

    let mut index = will_index(env, will_id);
    while index.len() >= MAX_RECORDS_PER_WILL {
        let evicted = index.pop_front_unchecked();
        env.storage()
            .persistent()
            .remove(&AuditKey::Record(evicted));
    }
    index.push_back(seq);
    env.storage()
        .persistent()
        .set(&AuditKey::Record(seq), &entry);
    env.storage()
        .persistent()
        .set(&AuditKey::WillIndex(will_id), &index);

    #[allow(deprecated)]
    env.events()
        .publish((symbol_short!("audit"), will_id), entry);
    seq
}

/// One record by sequence number, if still retained.
pub fn get(env: &Env, seq: u64) -> Option<AuditRecord> {
    env.storage().persistent().get(&AuditKey::Record(seq))
}

/// Number of records retained for `will_id`.
pub fn count(env: &Env, will_id: u64) -> u32 {
    will_index(env, will_id).len()
}

/// Records for `will_id` with `seq > after` (pass 0 to start), oldest first,
/// at most `limit` (capped at `MAX_PAGE_SIZE`). Pass the last returned `seq`
/// as `after` to fetch the next page.
pub fn page(env: &Env, will_id: u64, after: u64, limit: u32) -> Vec<AuditRecord> {
    collect(env, will_id, after, limit, |_| true)
}

/// Like [`page`], restricted to one action.
pub fn by_action(
    env: &Env,
    will_id: u64,
    action: &Symbol,
    after: u64,
    limit: u32,
) -> Vec<AuditRecord> {
    collect(env, will_id, after, limit, |r| &r.action == action)
}

/// Like [`page`], restricted to one actor.
pub fn by_actor(
    env: &Env,
    will_id: u64,
    actor: &Address,
    after: u64,
    limit: u32,
) -> Vec<AuditRecord> {
    collect(env, will_id, after, limit, |r| {
        r.actor.as_ref() == Some(actor)
    })
}

fn collect(
    env: &Env,
    will_id: u64,
    after: u64,
    limit: u32,
    keep: impl Fn(&AuditRecord) -> bool,
) -> Vec<AuditRecord> {
    let limit = limit.min(MAX_PAGE_SIZE);
    let mut out = Vec::new(env);
    for seq in will_index(env, will_id).iter() {
        if out.len() >= limit {
            break;
        }
        if seq <= after {
            continue;
        }
        if let Some(entry) = get(env, seq) {
            if keep(&entry) {
                out.push_back(entry);
            }
        }
    }
    out
}
