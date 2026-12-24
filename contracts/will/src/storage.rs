//! Persistent storage helpers for the SoroWill contract.
//!
//! All will state lives in persistent storage keyed by a `DataKey`. Owner and
//! beneficiary indexes are maintained as `Vec<u64>` of will ids so the
//! contract can answer `get_wills_by_owner` / `get_wills_by_beneficiary`
//! without an off-chain indexer. Guardian votes are tracked per
//! `(will_id, guardian)` pair with a timestamp so they can expire over time,
//! and cleared independently when a guardian-release cycle resets.

use soroban_sdk::{contracttype, panic_with_error, Address, Env, Map, Val, Vec};

use crate::errors::WillError;
use crate::migration;
use crate::types::{
    Beneficiary, GuardianVoteReason, ProtocolStats, TokenLockedBalance, Will, WillStatus,
    WillStatusTransition,
};

/// Number of ledgers in one calendar day, assuming a **5-second average ledger
/// close time** on the Stellar network.
///
/// ```text
/// 86,400 seconds/day ÷ 5 seconds/ledger = 17,280 ledgers/day
/// ```
///
/// ## What to change if the network's close time shifts
///
/// If Stellar's average close time moves away from 5 seconds (it has drifted
/// historically as the network has evolved), update this constant to reflect
/// the new average:
///
/// ```text
/// new_value = 86_400 / new_average_close_time_in_seconds
/// ```
///
/// The change automatically propagates to `LIFETIME_THRESHOLD` and
/// `BUMP_AMOUNT` below, keeping the wall-clock safety margin intact without
/// requiring any further edits.
///
/// A redeployment is required to activate the updated value, because this
/// constant is compiled into the `.wasm` binary and is not configurable at
/// runtime.
///
/// ## Safety margin against close-time drift
///
/// `LIFETIME_THRESHOLD` and `BUMP_AMOUNT` are expressed as multiples of
/// `DAY_IN_LEDGERS` (30 days and 60 days respectively). This wide margin
/// deliberately over-provisions storage rent so that moderate close-time
/// drift — e.g. the average moving from 5 s to 6 s — does not immediately
/// imperil active wills: the bumped TTL would still cover roughly 50 real
/// days instead of 60, which is more than enough runway to notice and redeploy.
/// Only a sustained, large deviation (close time roughly doubling) would
/// shrink the effective window below a safe threshold.
const DAY_IN_LEDGERS: u32 = 17_280; // 86_400 s/day ÷ 5 s/ledger

/// Extend TTL once remaining lifetime drops below this many ledgers (~30 days
/// at the current 5-second close time; see `DAY_IN_LEDGERS` for how to adjust
/// this if the network's average close time changes).
const LIFETIME_THRESHOLD: u32 = DAY_IN_LEDGERS * 30;

/// Extend TTL out to this many ledgers when a bump is triggered (~60 days at
/// the current 5-second close time; see `DAY_IN_LEDGERS` for adjustment
/// guidance and the rationale for the extra safety margin).
const BUMP_AMOUNT: u32 = DAY_IN_LEDGERS * 60;

/// Seconds in a day, used to convert day-denominated expiry windows.
const SECONDS_PER_DAY: u64 = 86_400;

// The schema version's single definition lives in `migration` (re-exported
// at the crate root as `crate::CURRENT_SCHEMA_VERSION`), not here; an earlier
// duplicate of this constant used to live in this module too, but was
// consolidated away.

#[contracttype]
#[derive(Clone)]
pub(crate) enum DataKey {
    /// Monotonically increasing counter used to allocate will ids.
    NextWillId,
    /// Aggregate protocol statistics tracked on-chain.
    ProtocolStats,
    /// Full state of a will, keyed by its id.
    Will(u64),
    /// List of will ids owned by an address.
    OwnerWills(Address),
    /// List of will ids an address is named as a beneficiary of.
    BeneficiaryWills(Address),
    /// A guardian's vote record: stores `(timestamp, reason)` for time-weighted expiry.
    GuardianVote(u64, Address),
    /// A guardian's cancel-trigger vote record: separate namespace so release
    /// votes and cancel votes cannot interfere with each other.
    GuardianCancelVote(u64, Address),
    /// Audit trail of status transitions for a will.
    WillHistory(u64),
    /// Monotonically increasing counter of history entries ever appended for
    /// a will, used to stamp [`crate::types::WillStatusTransition::seq`]
    /// (#500). Kept apart from the `WillHistory` vector itself so it survives
    /// `MAX_HISTORY_ENTRIES` trimming unchanged -- the counter only ever goes
    /// up, regardless of how many old entries have been dropped from the
    /// front of the trail.
    WillHistorySeq(u64),
    /// Archived state of a will that has been Released or Cancelled.
    ArchivedWill(u64),
    /// Global index of all wills currently in `Triggered` status,
    /// used for efficient keeper/discovery queries.
    TriggeredWills,
    /// An amount of `token` still owed to `recipient` from `will_id`'s
    /// `distribute()` call, because the transfer failed at the time (#459).
    /// Removed once `retry_failed_payout` successfully delivers it. Entirely
    /// independent of the `Will` record's own lifecycle — a retry never
    /// re-reads or re-validates the will, so it still succeeds even if the
    /// will has since been archived.
    FailedPayout(u64, Address, Address),
    /// Per-will configurable guardian vote expiry window in days (#692).
    /// When unset, falls back to `will.grace_period_days`.
    GuardianVoteExpiryDays(u64),
    GuardianCooldownDays(u64),
    /// Monotonically increasing counter used to allocate pool ids (#966).
    NextPoolId,
    /// Full state of a resource pool, keyed by its id (#966).
    Pool(u64),
    /// Monotonically increasing counter used to allocate timelock ids (#961).
    NextTimelockId,
    /// A pending time-locked operation, keyed by its id (#961).
    Timelock(u64),
}

/// The data stored for each guardian vote: the Unix timestamp when the vote
/// was cast and the reason code the guardian provided.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardianVoteRecord {
    pub timestamp: u64,
    pub reason: GuardianVoteReason,
}

/// Allocates and returns the next available will id, starting at `1`.
///
/// Also extends the contract instance's TTL on every call so the `NextWillId`
/// counter — and all other instance-storage entries — stay live for at least
/// [`LIFETIME_THRESHOLD`] more ledgers, with a bump to [`BUMP_AMOUNT`] when
/// that threshold is crossed. These constants mirror the values used for every
/// persistent-storage entry in the contract so the instance lifecycle is
/// managed consistently with the rest of the on-chain state.
/// The highest will id ever allocated (`0` if none have been), for callers
/// that need to walk `1..=allocated_will_ids(env)` such as index/search
/// rebuilds. Ids whose entry no longer resolves (archived or rolled back)
/// are simply skipped by the caller at load time.
pub fn allocated_will_ids(env: &Env) -> u64 {
    env.storage()
        .instance()
        .get(&DataKey::NextWillId)
        .unwrap_or(0)
}

pub fn next_will_id(env: &Env) -> u64 {
    let key = DataKey::NextWillId;
    let current: u64 = env.storage().instance().get(&key).unwrap_or(0);
    let next = current + 1;
    env.storage().instance().set(&key, &next);
    // Keep the contract instance alive for as long as the longest-lived will
    // it could ever serve. Without an explicit bump here, the instance TTL is
    // only extended by whatever the platform applies automatically (if
    // anything), whereas every other storage entry in this codebase bumps its
    // own TTL. This call brings instance storage in line with that policy.
    env.storage()
        .instance()
        .extend_ttl(LIFETIME_THRESHOLD, BUMP_AMOUNT);
    next
}

/// Allocates and returns the next available pool id, starting at `1` (#966).
#[allow(dead_code)] // no caller anywhere in this crate; #966's feature was never built
pub fn next_pool_id(env: &Env) -> u64 {
    let key = DataKey::NextPoolId;
    let current: u64 = env.storage().instance().get(&key).unwrap_or(0);
    let next = current + 1;
    env.storage().instance().set(&key, &next);
    env.storage()
        .instance()
        .extend_ttl(LIFETIME_THRESHOLD, BUMP_AMOUNT);
    next
}

/// Loads the current protocol statistics from instance storage.
pub fn get_protocol_stats(env: &Env) -> ProtocolStats {
    let key = DataKey::ProtocolStats;
    env.storage()
        .instance()
        .get(&key)
        .unwrap_or_else(|| ProtocolStats {
            active_will_count: 0,
            total_locked_by_token: Vec::new(env),
        })
}

/// Persists protocol statistics in instance storage.
pub fn save_protocol_stats(env: &Env, stats: &ProtocolStats) {
    env.storage().instance().set(&DataKey::ProtocolStats, stats);
}

/// Increments the active-will counter by one.
pub fn increment_active_will_count(env: &Env) {
    let mut stats = get_protocol_stats(env);
    stats.active_will_count += 1;
    save_protocol_stats(env, &stats);
}

/// Decrements the active-will counter by one if it is greater than zero.
pub fn decrement_active_will_count(env: &Env) {
    let mut stats = get_protocol_stats(env);
    if stats.active_will_count > 0 {
        stats.active_will_count -= 1;
    }
    save_protocol_stats(env, &stats);
}

/// Adds or subtracts a token amount from the protocol's locked-balance
/// totals.
///
/// An entry whose `total_locked` returns to exactly zero is dropped rather
/// than kept as a permanent zero-balance row -- otherwise
/// `total_locked_by_token` grows by one entry per distinct token ever used,
/// forever, even for tokens with no current usage (#264).
pub fn adjust_locked_value(env: &Env, token: &Address, delta: i128) {
    let mut stats = get_protocol_stats(env);
    let mut found = false;
    let mut updated = Vec::new(env);
    for entry in stats.total_locked_by_token.iter() {
        if entry.token == *token {
            found = true;
            let next_total = entry.total_locked + delta;
            if next_total != 0 {
                updated.push_back(TokenLockedBalance {
                    token: entry.token.clone(),
                    total_locked: next_total,
                });
            }
        } else {
            updated.push_back(entry.clone());
        }
    }
    if !found && delta != 0 {
        updated.push_back(TokenLockedBalance {
            token: token.clone(),
            total_locked: delta,
        });
    }
    stats.total_locked_by_token = updated;
    save_protocol_stats(env, &stats);
}

/// Applies `sign * amount` to the protocol's locked totals for every entry in
/// a will's `balances` map. Use `1` when balances enter the contract and `-1`
/// when they leave it (release, cancellation), so multi-token wills keep the
/// per-token totals in sync with [`recompute_protocol_stats`].
pub fn adjust_locked_for_balances(env: &Env, balances: &Map<Address, i128>, sign: i128) {
    for (token, amount) in balances.iter() {
        if amount != 0 {
            adjust_locked_value(env, &token, sign * amount);
        }
    }
}

/// Returns `true` when a will in `status` still counts towards
/// `ProtocolStats::active_will_count` and `total_locked_by_token`.
pub fn is_live_status(status: WillStatus) -> bool {
    matches!(
        status,
        WillStatus::PendingConfirmation | WillStatus::Active | WillStatus::Triggered
    )
}

/// Recomputes protocol statistics from scratch by walking every will id ever
/// allocated (`1..=NextWillId`) and summing live wills.
///
/// Archived wills live under `DataKey::ArchivedWill` and are terminal, so
/// they are skipped along with any id whose entry no longer exists. Each id
/// costs one persistent read, so this is only intended for audits/repairs and
/// will exceed the per-transaction budget once the protocol holds enough
/// wills; callers should fall back to off-chain reconciliation at that point.
pub fn recompute_protocol_stats(env: &Env) -> ProtocolStats {
    let last_id: u64 = env
        .storage()
        .instance()
        .get(&DataKey::NextWillId)
        .unwrap_or(0);

    let mut active_will_count: u64 = 0;
    // There is no token delisting: a token only leaves the totals when every live
    // will's balance in it reaches zero, and zero totals are dropped from the
    // summary (see `get_protocol_stats`). Nothing is lost when a token is removed (#634).
    let mut totals: Map<Address, i128> = Map::new(env);
    let mut id = 1u64;
    while id <= last_id {
        if let Some(will) = env
            .storage()
            .persistent()
            .get::<_, Will>(&DataKey::Will(id))
        {
            if is_live_status(will.status) {
                active_will_count += 1;
                for (token, amount) in will.balances.iter() {
                    let prev = totals.get(token.clone()).unwrap_or(0);
                    totals.set(token, prev + amount);
                }
            }
        }
        id += 1;
    }

    // Preserve the token order of the stored stats so the result can be
    // compared field-for-field; tokens that are no longer locked anywhere are
    // reported with a zero total rather than dropped.
    let stored = get_protocol_stats(env);
    let mut total_locked_by_token = Vec::new(env);
    for entry in stored.total_locked_by_token.iter() {
        let total = totals.get(entry.token.clone()).unwrap_or(0);
        totals.remove(entry.token.clone());
        total_locked_by_token.push_back(TokenLockedBalance {
            token: entry.token,
            total_locked: total,
        });
    }
    for (token, total) in totals.iter() {
        total_locked_by_token.push_back(TokenLockedBalance {
            token,
            total_locked: total,
        });
    }

    ProtocolStats {
        active_will_count,
        total_locked_by_token,
    }
}

/// Persists a will's state and refreshes its storage TTL.
/// Persists a will's state, refreshing its storage TTL unless the will has
/// reached a terminal state.
///
/// `Released` and `Cancelled` are terminal: every entry point that could touch
/// a will again first asserts it is `Active` or `Triggered`, so nothing can
/// ever mutate one. Extending the TTL of a terminal will buys 60 more days of
/// rent for an entry that only `get_will` can read, at a price proportional to
/// its size. The entry is still written — readers keep seeing the final state
/// for the remainder of the TTL bought by the will's last active operation —
/// it just stops being renewed.
pub fn save_will(env: &Env, will: &Will) {
    let key = DataKey::Will(will.id);
    if let Some(previous) = env.storage().persistent().get::<_, Will>(&key) {
        for guardian in previous.guardians.iter() {
            let address = guardian.address.clone();
            let mut still_guardian = false;
            for current in will.guardians.iter() {
                if current.address == address {
                    still_guardian = true;
                    break;
                }
            }
            if !still_guardian {
                env.storage()
                    .persistent()
                    .remove(&DataKey::GuardianVote(will.id, address.clone()));
                env.storage()
                    .persistent()
                    .remove(&DataKey::GuardianCancelVote(will.id, address));
            }
        }
    }
    write_will(env, will);
}

/// Writes `will` without the guardian-cleanup pre-read that [`save_will`]
/// performs (issue #734).
///
/// Only for entry points that leave `will.guardians` exactly as they loaded
/// it. The pre-read exists solely to find guardians that were dropped from the
/// list and clear their votes; when the list is unchanged that scan finds
/// nothing, so skipping it saves a full decode of the stored will on every
/// call without changing what is written. Entry points that replace the
/// guardian list must keep calling [`save_will`].
pub fn save_will_guardians_unchanged(env: &Env, will: &Will) {
    write_will(env, will);
}

/// Persists the will entry and renews its TTL unless it is terminal.
fn write_will(env: &Env, will: &Will) {
    let key = DataKey::Will(will.id);
    env.storage().persistent().set(&key, will);
    // Any write can change what a cached read would return, so the cache
    // entry for this will is dropped before the new value becomes visible.
    crate::contract_cache::invalidate(env, will.id);
    if !matches!(will.status, WillStatus::Released | WillStatus::Cancelled) {
        env.storage()
            .persistent()
            .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
    }
}

/// Loads a will by id, returning `WillError::WillNotFound` if it does not exist.
///
/// # Archived-entry limitation (issue #166)
///
/// Soroban's persistent-storage API does not expose *why* a key is absent.
/// This function therefore maps every `None` result to
/// [`WillError::WillNotFound`], which conflates three materially different
/// situations:
///
/// 1. **Never created** — the id was never allocated by `create_will`.
/// 2. **Explicitly archived** — the will reached a terminal state and was
///    moved to the `ArchivedWill` namespace by [`archive_will`].
/// 3. **TTL-archived by the network** — the will's persistent entry lapsed
///    (terminal wills no longer renew their TTL, see [`save_will`]) and was
///    archived by Soroban once its TTL hit zero.
///
/// With soroban-sdk 22 there is **no API to distinguish an archived-but-
/// existing entry from a truly absent one**: `has`/`get` treat archived keys
/// as missing (in the test host they surface a testing-only diagnostic; on
/// the live network an invocation that touches an archived entry fails at the
/// host level before contract code runs). Callers — including the SDK and app,
/// which treat [`WillError::WillNotFound`] as "no such will" — cannot tell a
/// genuinely nonexistent will apart from one that exists on-chain but needs to
/// be restored, and a will that was explicitly archived cannot be located via
/// this function at all.
///
/// A dedicated `WillArchived` error code is deferred to a follow-up: it is
/// not implementable with the current SDK version, so this documentation is
/// the contract's contract with its consumers until the storage API grows an
/// archived-entry probe.
///
/// # Schema versioning (issue #446)
///
/// The entry is read as a raw `Val` and decoded through
/// [`migration::decode_will`], so wills written with an older `Will` layout
/// still load after a field is added. A will that matches no known layout
/// yields [`WillError::UnsupportedSchemaVersion`].
pub fn load_will(env: &Env, will_id: u64) -> Result<Will, WillError> {
    let key = DataKey::Will(will_id);
    let raw: Val = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(WillError::WillNotFound)?;
    migration::decode_will(env, &raw)
}

/// Adds `will_id` to the index list stored at `key`, if not already present.
///
/// Enforces [`MAX_WILLS_PER_INDEX`]: if the list is already at the cap and
/// `will_id` is not already in it, this panics with [`WillError::TooManyWills`]
/// before any write happens. This prevents the serialised `Vec<u64>` from
/// growing large enough to hit Soroban's per-entry size ceiling, which would
/// cause a mid-`create_will` failure after the token transfer has already
/// succeeded.
///
/// The write and the TTL bump are skipped when the id is already indexed: the
/// resulting entry would be byte-for-byte identical, so paying to store it
/// again buys nothing.
fn index_push(env: &Env, key: DataKey, will_id: u64) {
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    if !ids.contains(will_id) {
        if ids.len() >= MAX_WILLS_PER_INDEX {
            panic_with_error!(env, WillError::TooManyWills);
        }
        ids.push_back(will_id);
        env.storage().persistent().set(&key, &ids);
        env.storage()
            .persistent()
            .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
    }
}

/// Checks, without writing anything, that indexing a brand-new will for
/// `owner` and each of `beneficiaries` would not exceed
/// [`MAX_WILLS_PER_INDEX`] for any of them.
///
/// A newly allocated will id can never already be present in an existing
/// index, so this only needs to check each index's current length against
/// the cap -- unlike [`index_push`], it never needs the will id itself.
///
/// Called by `create_will` before any token transfer, so a call that was
/// always going to fail this cap does so on the cheap in-contract check
/// rather than after the transfer already succeeded (#260).
pub fn assert_index_capacity(env: &Env, owner: &Address, beneficiaries: &Vec<Beneficiary>) {
    assert_single_index_capacity(env, &DataKey::OwnerWills(owner.clone()));
    for beneficiary in beneficiaries.iter() {
        assert_single_index_capacity(env, &DataKey::BeneficiaryWills(beneficiary.address.clone()));
    }
}

fn assert_single_index_capacity(env: &Env, key: &DataKey) {
    let ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(key)
        .unwrap_or_else(|| Vec::new(env));
    if ids.len() >= MAX_WILLS_PER_INDEX {
        panic_with_error!(env, WillError::TooManyWills);
    }
}

/// Adds `will_id` to the index of wills owned by `owner`, if not already present.
pub fn index_by_owner(env: &Env, owner: &Address, will_id: u64) {
    index_push(env, DataKey::OwnerWills(owner.clone()), will_id);
}

/// Adds `will_id` to the index of wills `beneficiary` is named in, if not already present.
pub fn index_by_beneficiary(env: &Env, beneficiary: &Address, will_id: u64) {
    index_push(env, DataKey::BeneficiaryWills(beneficiary.clone()), will_id);
}

/// Removes `will_id` from the index of wills `beneficiary` is named in.
///
/// Used by `update_beneficiaries` to keep the reverse index accurate when a
/// beneficiary is dropped from a will. Returns without writing when the id is
/// not in the list, so an address that was never indexed costs a read instead
/// of a read plus a pointless rewrite.
///
/// Uses order-preserving removal to maintain the monotonic ordering invariant
/// that `paginate_ids` depends on.
///
/// The TTL is refreshed after every write so that an index entry that is only
/// ever pruned (never freshly added to) does not expire before the underlying
/// wills do.
pub fn remove_beneficiary_index(env: &Env, beneficiary: &Address, will_id: u64) {
    let key = DataKey::BeneficiaryWills(beneficiary.clone());
    let Some(ids) = env.storage().persistent().get::<_, Vec<u64>>(&key) else {
        return;
    };
    let Some(_index) = ids.first_index_of(will_id) else {
        return;
    };
    let mut new_ids = Vec::new(env);
    for id in ids.iter() {
        if id != will_id {
            new_ids.push_back(id);
        }
    }
    env.storage().persistent().set(&key, &new_ids);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Removes `will_id` from the index of wills owned by `owner`.
///
/// Used by `distribute` and `cancel_will` to keep the owner index accurate
/// after a will reaches a terminal state. Returns without writing when the id
/// is not in the list.
///
/// Uses order-preserving removal to maintain the monotonic ordering invariant
/// that `paginate_ids` depends on.
pub fn remove_owner_index(env: &Env, owner: &Address, will_id: u64) {
    let key = DataKey::OwnerWills(owner.clone());
    let Some(ids) = env.storage().persistent().get::<_, Vec<u64>>(&key) else {
        return;
    };
    let Some(_index) = ids.first_index_of(will_id) else {
        return;
    };
    let mut new_ids = Vec::new(env);
    for id in ids.iter() {
        if id != will_id {
            new_ids.push_back(id);
        }
    }
    env.storage().persistent().set(&key, &new_ids);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Returns the list of will ids owned by `owner`.
pub fn get_owner_wills(env: &Env, owner: &Address) -> Vec<u64> {
    let key = DataKey::OwnerWills(owner.clone());
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env))
}

/// Returns the list of will ids `beneficiary` is named in.
pub fn get_beneficiary_wills(env: &Env, beneficiary: &Address) -> Vec<u64> {
    let key = DataKey::BeneficiaryWills(beneficiary.clone());
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env))
}

/// Adds `will_id` to the global index of Triggered wills, if not already present.
///
/// ## Why this index is bounded
///
/// Unlike the per-address `OwnerWills` / `BeneficiaryWills` indexes, this one
/// is shared by the whole protocol, so a hard [`MAX_WILLS_PER_INDEX`] cap
/// would be actively harmful here: any single address triggering a will could
/// push the *global* index to the cap and make `trigger_will` fail for
/// everyone (#368). The size is instead kept down by construction:
///
/// 1. **Entries only exist while a will is `Triggered`.** Every path that
///    moves a will out of `Triggered` — `emergency_checkin`,
///    `guardian_cancel_trigger`, `release_inheritance`, `guardian_trigger`,
///    `cancel_will`, and `archive_will` — calls [`unindex_triggered_will`]
///    first, so the index tracks the live trigger set rather than a
///    cumulative history.
/// 2. **Wills are removed from it on every other terminal transition too**
///    (see `storage::archive_will`), so a will that is settled and archived
///    leaves nothing behind.
/// 3. **A will is indexed at most once per trigger cycle**, and a cycle ends
///    with the will leaving `Triggered`, so the index cannot accumulate
///    duplicates or repeats.
///
/// In the steady state the index therefore holds one id per will that is
/// concurrently inside its grace period, which is bounded by how many wills
/// are live at once rather than by total history.
///
/// Reads are still bounded per call: [`get_triggered_wills_page`] pages the
/// vector with [`paginate_ids`] so a keeper bot never has to deserialise the
/// whole index. That is why no cap is applied on the write path.
pub fn index_triggered_will(env: &Env, will_id: u64) {
    let key = DataKey::TriggeredWills;
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    if !ids.contains(will_id) {
        ids.push_back(will_id);
        env.storage().persistent().set(&key, &ids);
        env.storage()
            .persistent()
            .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
    }
}

/// Removes `will_id` from the global index of Triggered wills.
///
/// Called when a will transitions *away* from `Triggered` (e.g. via
/// `emergency_checkin` or `release_inheritance`). Returns without writing
/// when the id is not in the list, so the common case costs a read instead
/// of a read plus a rewrite.
///
/// Refreshes the TTL after a successful write, matching
/// [`index_triggered_will`] and the other removal helpers (`#69`). Without
/// it, a period in which *only* Triggered wills leave the index never renews
/// the `TriggeredWills` entry, so an index that is exclusively pruned — the
/// steady state of a long-running protocol — would slowly walk its TTL down
/// to zero and take the remaining still-Triggered ids with it.
pub fn unindex_triggered_will(env: &Env, will_id: u64) {
    let key = DataKey::TriggeredWills;
    let Some(mut ids) = env.storage().persistent().get::<_, Vec<u64>>(&key) else {
        return;
    };
    let Some(index) = ids.first_index_of(will_id) else {
        return;
    };
    ids.remove_unchecked(index);
    env.storage().persistent().set(&key, &ids);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Returns the full list of will ids currently in `Triggered` status.
///
/// Internal-only helper: it deserialises the entire index. The public
/// entry point is [`get_triggered_wills_page`], which bounds the read.
pub fn get_triggered_wills(env: &Env) -> Vec<u64> {
    let key = DataKey::TriggeredWills;
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env))
}

/// Returns one page of the `Triggered` index, for `get_triggered_wills`.
///
/// Delegates to [`paginate_ids`], so `cursor` is an exclusive will id (pass
/// `None` or `0` for the first page) and `limit` is capped at
/// [`MAX_PAGE_SIZE`]. Callers page until a returned page is shorter than the
/// limit, or empty, to know they have seen the whole index.
///
/// This relies on the same **ORDERING INVARIANT** as every other paginated
/// index: the vector must stay monotonically ascending, and
/// [`unindex_triggered_will`] must keep using order-preserving removal (it
/// does — `remove_unchecked`, not swap-with-last), so removing a triggered id
/// in the middle never causes a later id to be skipped or repeated across
/// pages. Ids are appended in allocation order and never rewritten, so the
/// vector is ascending by construction.
pub fn get_triggered_wills_page(env: &Env, cursor: Option<u64>, limit: u32) -> Vec<u64> {
    let ids = get_triggered_wills(env);
    paginate_ids(env, &ids, cursor, limit)
}

/// Returns the full vote record for `guardian` in the current trigger cycle
/// for `will_id`, or `None` if they have not voted.
pub fn get_guardian_vote(
    env: &Env,
    will_id: u64,
    guardian: &Address,
) -> Option<GuardianVoteRecord> {
    let key = DataKey::GuardianVote(will_id, guardian.clone());
    env.storage().persistent().get(&key)
}

/// Returns the configured guardian vote expiry window (in days) for `will`,
/// falling back to `will.grace_period_days` when no custom window is set (#692).
pub fn get_guardian_vote_expiry_days(env: &Env, will: &Will) -> u64 {
    let key = DataKey::GuardianVoteExpiryDays(will.id);
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or(will.grace_period_days)
}

/// Sets a custom guardian vote expiry window (in days) for `will_id` (#692).
pub fn set_guardian_vote_expiry_days(env: &Env, will_id: u64, expiry_days: u64) {
    let key = DataKey::GuardianVoteExpiryDays(will_id);
    env.storage().persistent().set(&key, &expiry_days);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Removes any custom guardian vote expiry window for `will_id`.
pub fn clear_guardian_vote_expiry_days(env: &Env, will_id: u64) {
    let key = DataKey::GuardianVoteExpiryDays(will_id);
    env.storage().persistent().remove(&key);
}

/// Returns whether a vote recorded at `vote_timestamp` is still inside its
/// `expiry_days` window at `now`, i.e. whether it has not expired yet.
///
/// This is the single expiry rule shared by every guardian-vote reader:
/// [`has_guardian_voted`], [`has_guardian_cancel_voted`] and
/// `WillContract::get_guardian_vote_status`. Keeping one implementation means
/// a fix (or a mistake) in the expiry arithmetic can no longer land in one
/// call site and miss another (#359).
///
/// The elapsed-time subtraction is **saturating**. If `now` is earlier than
/// the recorded timestamp — clock skew, a rewound test ledger, or repaired /
/// corrupted state — the elapsed time is treated as zero and the record is
/// live, rather than underflowing and panicking the transaction.
pub fn vote_is_live(now: u64, vote_timestamp: u64, expiry_days: u64) -> bool {
    now.saturating_sub(vote_timestamp) <= expiry_days.saturating_mul(SECONDS_PER_DAY)
}

/// Returns whether `guardian` has a non-expired vote in the current trigger
/// cycle for `will_id`. A vote is considered expired if `now - vote_timestamp`
/// exceeds `expiry_days * SECONDS_PER_DAY` (see [`vote_is_live`]).
///
/// A record timestamped *after* `now` is reported as **not voted** here, even
/// though [`vote_is_live`] treats such a record as live: these helpers feed
/// the quorum counters, and a quorum must never be reachable from a vote that
/// has not been cast yet. The read-only `get_guardian_vote_status` query
/// reports the stored record instead (#359).
pub fn has_guardian_voted(
    env: &Env,
    will_id: u64,
    guardian: &Address,
    now: u64,
    expiry_days: u64,
) -> bool {
    if let Some(record) = get_guardian_vote(env, will_id, guardian) {
        now >= record.timestamp && vote_is_live(now, record.timestamp, expiry_days)
    } else {
        false
    }
}

/// Records that `guardian` has voted in the current trigger cycle for `will_id`,
/// storing the vote timestamp and reason code.
pub fn set_guardian_voted(
    env: &Env,
    will_id: u64,
    guardian: &Address,
    timestamp: u64,
    reason: GuardianVoteReason,
) {
    let key = DataKey::GuardianVote(will_id, guardian.clone());
    let record = GuardianVoteRecord { timestamp, reason };
    env.storage().persistent().set(&key, &record);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Recomputes the live `(weight, count)` of release votes for `will` from
/// storage, counting each guardian at most once and ignoring expired votes.
///
/// Tallying from the per-guardian records (rather than incrementing a running
/// counter on every call) is what deduplicates votes (#458): a guardian who
/// re-votes after their previous vote expired replaces that record instead of
/// being counted a second time.
///
/// `lib.rs` has its own private `tally_guardian_votes` that production entry
/// points call instead (same #453/#458 fix, folded into one function
/// parameterised over release vs. cancel votes); this one, and the sibling
/// `tally_guardian_cancel_votes`/`recount_guardian_votes`/
/// `recount_guardian_cancel_votes`/`purge_removed_guardian_votes` below, are
/// an independent solution to the same problem, kept with their own tests.
#[allow(dead_code)]
pub fn tally_guardian_votes(env: &Env, will: &Will, now: u64, expiry_days: u64) -> (u32, u32) {
    let mut weight: u32 = 0;
    let mut count: u32 = 0;
    for guardian in will.guardians.iter() {
        if has_guardian_voted(env, will.id, &guardian.address, now, expiry_days) {
            weight = weight.saturating_add(guardian.weight);
            count += 1;
        }
    }
    (weight, count)
}

/// Cancel-vote counterpart of [`tally_guardian_votes`].
#[allow(dead_code)]
pub fn tally_guardian_cancel_votes(
    env: &Env,
    will: &Will,
    now: u64,
    expiry_days: u64,
) -> (u32, u32) {
    let mut weight: u32 = 0;
    let mut count: u32 = 0;
    for guardian in will.guardians.iter() {
        if has_guardian_cancel_voted(env, will.id, &guardian.address, now, expiry_days) {
            weight = weight.saturating_add(guardian.weight);
            count += 1;
        }
    }
    (weight, count)
}

/// Removes the trigger vote recorded for `guardian` against `will_id`, if any.
///
/// Used by `reject_guardian_role` so a guardian who withdraws consent after
/// voting stops contributing weight to the current cycle (#374).
pub fn clear_guardian_vote(env: &Env, will_id: u64, guardian: &Address) {
    let key = DataKey::GuardianVote(will_id, guardian.clone());
    env.storage().persistent().remove(&key);
}

/// Removes the cancel-trigger vote recorded for `guardian`, if any.
///
/// Counterpart to [`clear_guardian_vote`] for the cancel cycle (#374).
pub fn clear_guardian_cancel_vote(env: &Env, will_id: u64, guardian: &Address) {
    let key = DataKey::GuardianCancelVote(will_id, guardian.clone());
    env.storage().persistent().remove(&key);
}

/// Purges every stored vote belonging to guardians that have just been
/// removed from `will_id`'s guardian list (#658).
///
/// Guardian votes are tallied from the per-guardian `GuardianVote` /
/// `GuardianCancelVote` records (see [`tally_guardian_votes`] and
/// [`recount_guardian_votes`]), so a removed guardian's records would no
/// longer be counted by a fresh tally. The persisted
/// `guardian_vote_weight` / `guardian_votes` counters on the `Will` are,
/// however, carried forward across updates, so any weight a removed guardian
/// contributed before removal would keep inflating the count and could let a
/// later quorum be reached with fewer live votes than the threshold requires.
///
/// This helper removes both vote records for each address in `removed`, so
/// the accumulator can be recomputed from the surviving guardians alone.
/// Callers are expected to recompute the will's vote counters from
/// [`recount_guardian_votes`] / [`recount_guardian_cancel_votes`] after
/// calling this, so the stored tallies match the surviving guardian set.
///
/// Removal is idempotent: `remove` on an absent key is a no-op, so passing an
/// address that never voted costs nothing beyond the lookup. The list is
/// bounded by [`crate::MAX_GUARDIANS`] (at most two removals per address).
///
/// `update_guardians` ended up taking the simpler route of clearing every
/// vote unconditionally on any guardian-list change (#631, #702) rather than
/// diffing old vs. new guardians, so this more surgical helper is unused in
/// production; kept, with its own tests, as an earlier, targeted solution to
/// the same problem (#658).
#[allow(dead_code)]
pub fn purge_removed_guardian_votes(env: &Env, will_id: u64, removed: &Vec<Address>) {
    for guardian in removed.iter() {
        clear_guardian_vote(env, will_id, &guardian);
        clear_guardian_cancel_vote(env, will_id, &guardian);
    }
}

/// Clears all guardian votes cast against `will`, starting a fresh voting cycle.
///
/// Called whenever a will returns to `Active` (e.g. via `emergency_checkin`)
/// so that guardians can vote again in a subsequent incapacitation event.
///
/// `will.guardian_votes` holds the live tally from [`tally_guardian_votes`],
/// so a zero count means no *unexpired* `GuardianVote` entry exists and the
/// removals — up to [`crate::MAX_GUARDIANS`] of them — can be skipped. Any
/// expired record left behind is inert: it never counts toward a tally and is
/// overwritten if that guardian votes again. This is the common case: most
/// wills never see a guardian vote at all.
pub fn reset_guardian_votes(env: &Env, will: &Will) {
    for guardian in will.guardians.iter() {
        let key = DataKey::GuardianVote(will.id, guardian.address.clone());
        env.storage().persistent().remove(&key);
    }
}

/// Returns whether `guardian` has a non-expired cancel vote in the current
/// cycle for `will_id`.
///
/// Expiry is decided by [`vote_is_live`], the same rule `has_guardian_voted`
/// uses, and a record timestamped after `now` is likewise reported as not
/// voted so it cannot contribute weight to a cancel quorum (#359).
pub fn has_guardian_cancel_voted(
    env: &Env,
    will_id: u64,
    guardian: &Address,
    now: u64,
    expiry_days: u64,
) -> bool {
    let key = DataKey::GuardianCancelVote(will_id, guardian.clone());
    if let Some(record) = env
        .storage()
        .persistent()
        .get::<_, GuardianVoteRecord>(&key)
    {
        now >= record.timestamp && vote_is_live(now, record.timestamp, expiry_days)
    } else {
        false
    }
}

/// Records that `guardian` has cast a cancel-trigger vote for `will_id`.
pub fn set_guardian_cancel_voted(env: &Env, will_id: u64, guardian: &Address, timestamp: u64) {
    let key = DataKey::GuardianCancelVote(will_id, guardian.clone());
    let record = GuardianVoteRecord {
        timestamp,
        reason: GuardianVoteReason::Other,
    };
    env.storage().persistent().set(&key, &record);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Recomputes the release-vote tallies for `will` from the vote records that
/// are still live at `now`, deleting the expired ones on the way through.
///
/// [`has_guardian_voted`] treats a record older than `expiry_days` as absent,
/// but it leaves the record (and the will's persisted
/// `guardian_vote_weight` / `guardian_votes` counters) untouched. A guardian
/// could therefore vote once per expiry window and have every one of those
/// votes added on top of the previous one, reaching `guardian_threshold` alone
/// (#372). Recomputing from the live records keeps the counters and the
/// expiry rule in agreement: an expired vote contributes nothing.
///
/// Only the current guardian list is inspected — at most [`crate::MAX_GUARDIANS`]
/// keys, the same bound [`reset_guardian_votes`] walks — so this is cheap
/// enough to run on every vote.
///
/// Returns the live `(weight, votes)` tallies.
#[allow(dead_code)]
pub fn recount_guardian_votes(env: &Env, will: &Will, now: u64, expiry_days: u64) -> (u32, u32) {
    let mut weight: u32 = 0;
    let mut votes: u32 = 0;
    for guardian in will.guardians.iter() {
        let key = DataKey::GuardianVote(will.id, guardian.address.clone());
        if env
            .storage()
            .persistent()
            .get::<_, GuardianVoteRecord>(&key)
            .is_none()
        {
            continue;
        }
        if has_guardian_voted(env, will.id, &guardian.address, now, expiry_days) {
            weight = weight.saturating_add(guardian.weight);
            votes = votes.saturating_add(1);
        } else {
            // Expired: drop the row so it cannot be recounted on a later pass.
            env.storage().persistent().remove(&key);
        }
    }
    (weight, votes)
}

/// Recomputes the cancel-vote tallies for `will` from the cancel-vote records
/// that are still live at `now`, deleting the expired ones on the way through.
///
/// The cancel-vote counterpart of [`recount_guardian_votes`], with the same
/// rationale: a cancel quorum must not be reachable by one guardian voting
/// repeatedly across successive expiry windows (#372).
///
/// Returns the live `(weight, votes)` tallies.
#[allow(dead_code)]
pub fn recount_guardian_cancel_votes(
    env: &Env,
    will: &Will,
    now: u64,
    expiry_days: u64,
) -> (u32, u32) {
    let mut weight: u32 = 0;
    let mut votes: u32 = 0;
    for guardian in will.guardians.iter() {
        let key = DataKey::GuardianCancelVote(will.id, guardian.address.clone());
        if env
            .storage()
            .persistent()
            .get::<_, GuardianVoteRecord>(&key)
            .is_none()
        {
            continue;
        }
        if has_guardian_cancel_voted(env, will.id, &guardian.address, now, expiry_days) {
            weight = weight.saturating_add(guardian.weight);
            votes = votes.saturating_add(1);
        } else {
            env.storage().persistent().remove(&key);
        }
    }
    (weight, votes)
}

/// Clears all guardian cancel-trigger votes for `will`, starting a fresh cycle.
///
/// Called when a cancel-trigger vote reaches quorum (returning the will to
/// `Active`) so the cancel-vote counters are clean for any future triggered state.
/// Skipped when `guardian_cancel_votes == 0` to avoid unnecessary storage reads.
pub fn reset_guardian_cancel_votes(env: &Env, will: &Will) {
    if will.guardian_cancel_votes == 0 {
        return;
    }
    for guardian in will.guardians.iter() {
        let key = DataKey::GuardianCancelVote(will.id, guardian.address.clone());
        env.storage().persistent().remove(&key);
    }
}

// ── Paginated index lookups ──────────────────────────────────────────────

/// Returns a bounded page of will ids from a `Vec<u64>` index.
///
/// If `cursor` is `Some(id)`, results start *after* that id (exclusive).
/// `limit` is capped at [`MAX_PAGE_SIZE`].
///
/// **ORDERING INVARIANT**: This function assumes the index vector stays
/// monotonically ordered (ascending). If entries are removed via
/// `remove_beneficiary_index` or `remove_owner_index`, they MUST use
/// order-preserving removal. Non-order-preserving removal (e.g. swap-with-last)
/// breaks the cursor contract, causing entries to be permanently skipped or
/// duplicated across pages.
pub fn paginate_ids(env: &Env, ids: &Vec<u64>, cursor: Option<u64>, limit: u32) -> Vec<u64> {
    let page_size = limit.min(MAX_PAGE_SIZE);
    let mut result = Vec::new(env);
    if page_size == 0 {
        return result;
    }

    // Cursor semantics (#492): the cursor is a *value bound* ("ids strictly
    // greater than this"), never a position in the vector, so a cursor from
    // a stale query stays well-defined:
    // - if the cursor's own will was removed since the previous page, paging
    //   resumes right after where it used to be: nothing is skipped and
    //   nothing is repeated;
    // - wills added since the previous page get higher ids and appear on a
    //   later page;
    // - a cursor at or beyond the largest indexed id (out of bounds), or any
    //   cursor on an empty index, yields an empty page.
    // Every id is compared against the cursor (not just the leading run), so
    // a page can never contain an id at or below the cursor.
    if let Some(cursor_val) = cursor {
        // The index is ascending, so its last entry is the largest id.
        match ids.last() {
            Some(last) if cursor_val < last => {}
            _ => return result,
        }
    }

    for id in ids.iter() {
        if let Some(cursor_val) = cursor {
            if id <= cursor_val {
                continue;
            }
        }
        if result.len() >= page_size {
            break;
        }
        result.push_back(id);
    }
    result
}

/// Maximum number of will ids that a single address may have in its owner or
/// beneficiary index vector (`OwnerWills` / `BeneficiaryWills`).
///
/// Soroban persistent ledger entries have an upper bound on their serialized
/// size. An unbounded `Vec<u64>` index would eventually exceed that ceiling,
/// causing the append to fail mid-`create_will` — after the token transfer has
/// already succeeded — and permanently blocking any further creates for that
/// address. Capping the vector well below the theoretical limit prevents that
/// hard failure.
///
/// 1 000 entries × 8 bytes each = 8 KB of raw id data, comfortably inside
/// Soroban's max entry size and large enough to accommodate any realistic
/// on-chain use case.
///
/// When the cap is reached, [`WillError::TooManyWills`] is returned before the
/// token transfer happens, so no funds are ever locked in an un-indexable will.
#[cfg(not(test))]
pub const MAX_WILLS_PER_INDEX: u32 = 1_000;

/// Lowered cap used in unit tests so the limit can be exercised without
/// creating thousands of wills. Must stay >= `BATCH_MAX` (10) so a batch
/// filling a single owner's index to the batch-size limit in one call
/// doesn't spuriously trip this cap first.
#[cfg(test)]
pub const MAX_WILLS_PER_INDEX: u32 = 10;

/// Maximum number of status transitions retained per will in its
/// `WillHistory` entry.
///
/// Every recorded transition is appended to a single persistent vector, so a
/// will that cycles Active → Triggered → Active through repeated emergency
/// check-ins would otherwise grow that entry without bound: the write path
/// eventually risks the per-entry ledger size limit, and the read path
/// (`get_will_history`) deserialises and returns the whole trail in one call
/// with no way for a caller to page through it (#392).
///
/// A cap is preferred over a paged storage layout here because a will's
/// lifecycle is bounded in practice — the transitions are `create`, the
/// `check_in` / `emergency_checkin` / `trigger` / `release` / `cancel` family,
/// and a handful of guardian and settings updates — while the number of
/// *repeats* is what grows. Keeping the newest [`MAX_HISTORY_ENTRIES`]
/// transitions preserves every entry a reader actually needs (the current
/// state and how it got there) and bounds the entry at a few kilobytes,
/// comfortably inside Soroban's max entry size.
///
/// When the cap is reached the **oldest** entry is dropped, so the retained
/// trail is always the most recent [`MAX_HISTORY_ENTRIES`] transitions. This is
/// a deliberate trade of audit completeness for bounded storage: consumers who
/// need the full history should follow the off-chain event log, which is
/// append-only and never trimmed.
pub const MAX_HISTORY_ENTRIES: u32 = 50;

/// Maximum number of wills returned per page.
pub const MAX_PAGE_SIZE: u32 = 50;

/// Allocates and persists the next history sequence number for `will_id`
/// (#500). Starts at `1` so `0` can unambiguously mean "no entries yet" for
/// any caller that wants it.
fn next_history_seq(env: &Env, will_id: u64) -> u64 {
    let key = DataKey::WillHistorySeq(will_id);
    let next: u64 = env.storage().persistent().get(&key).unwrap_or(0) + 1;
    env.storage().persistent().set(&key, &next);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
    next
}

/// Appends a status transition entry to `will_id`'s on-chain audit trail.
///
/// Stamps the entry with the next value from `will_id`'s dedicated sequence
/// counter (#500) -- any `seq` already set on `transition` is overwritten, so
/// callers never need to (and cannot accidentally mis-)track sequencing
/// themselves. This is what lets a reader distinguish "this entry was
/// trimmed" (a gap in `seq`) from "nothing changed here", which a purely
/// positional read of the trail cannot do once [`MAX_HISTORY_ENTRIES`]
/// trimming has shifted every later entry's index.
///
/// Trims the oldest entries once the trail reaches [`MAX_HISTORY_ENTRIES`] so
/// the persistent entry stays bounded (see that constant for the rationale).
pub fn append_history(env: &Env, will_id: u64, transition: &WillStatusTransition) {
    let mut transition = transition.clone();
    transition.seq = next_history_seq(env, will_id);

    let key = DataKey::WillHistory(will_id);
    let mut history: Vec<WillStatusTransition> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env));
    history.push_back(transition);
    // Drop from the front until the trail fits the cap. A `while` loop rather
    // than a single indexed removal keeps this correct if a future change
    // appends more than one entry per call.
    while history.len() > MAX_HISTORY_ENTRIES {
        history.remove(0);
    }
    env.storage().persistent().set(&key, &history);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Returns the retained audit trail for `will_id`.
///
/// The trail holds at most [`MAX_HISTORY_ENTRIES`] transitions — the most
/// recent ones. Callers that want a bounded slice can page through it with
/// [`paginate_history`] instead of taking the whole vector.
pub fn get_history(env: &Env, will_id: u64) -> Vec<WillStatusTransition> {
    let key = DataKey::WillHistory(will_id);
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or_else(|| Vec::new(env))
}

/// Returns a bounded page of `will_id`'s audit trail, oldest-first.
///
/// `cursor` is an optional zero-based index into the trail; results start at
/// that offset. `limit` is capped at [`MAX_PAGE_SIZE`], matching the other
/// paginated reads in this contract.
///
/// The cursor is positional rather than keyed like [`paginate_ids`]'s will-id
/// cursor because history entries carry no sortable key of their own — the
/// only ordering they have is their position in the trail, and the trail is
/// append-then-trim-from-the-front. A caller paging from the start therefore
/// holds a stable view for the duration of the walk as long as no transition
/// is appended past it; once the cap trims the front, earlier offsets shift and
/// the walk should restart. That is acceptable because the tail is what
/// matters and `cursor: None` always returns the newest-and-oldest-remaining
/// page from the start of the retained window.
pub fn paginate_history(
    env: &Env,
    will_id: u64,
    cursor: Option<u32>,
    limit: u32,
) -> Vec<WillStatusTransition> {
    let history = get_history(env, will_id);
    let page_size = limit.min(MAX_PAGE_SIZE);
    let start = cursor.unwrap_or(0);
    let mut result = Vec::new(env);
    let mut index = 0u32;
    for entry in history.iter() {
        if index >= start && result.len() < page_size {
            result.push_back(entry);
        }
        index += 1;
        if index >= start.saturating_add(page_size) {
            break;
        }
    }
    result
}

/// Archives a will by moving it to the archived storage and removing it from
/// active storage and indexes. The archived will's TTL is not extended, so it
/// will eventually be garbage-collected by Soroban's state archival system.
///
/// # History and guardian votes do not survive archival
///
/// Archival drops the will's `WillHistory` entry and every `GuardianVote` /
/// `GuardianCancelVote` entry belonging to its guardians, rather than leaving
/// them to outlive the will (#393). It also removes the will's id from the
/// `TriggeredWills` index when the will was `Triggered` at archival time
/// (`unindex_triggered_will`, below). Together these mean archiving a will
/// leaves no pending guardian vote or triggered-state entry that could
/// become live again if the archival were ever reversed (#462) — there is
/// nothing left to reactivate. This is a deliberate decision, not an
/// oversight:
///
/// - **The entries would be unreachable anyway.** `load_will` only ever reads
///   the `Will` key, so a retained `WillHistory` entry describes a will no
///   query can resolve — `get_will_history` is the sole reader, and the
///   archived will it describes is not loadable. Keeping it costs rent for an
///   orphan.
/// - **They keep occupying ledger state until they expire.** A history entry
///   and up to `MAX_GUARDIANS` vote entries per cycle survive for the ~60 days
///   their last TTL bump bought them. An attacker cannot profit from that, but
///   a permissionless caller triggering archival on many settled wills would
///   strand the entries of all of them at once.
/// - **The off-chain record is the durable one.** Every state-mutating entry
///   point publishes an event, and the archived `Will` itself retains the final
///   status, balances, and parties until Soroban's state archival collects it.
///   On-chain history is a convenience for the live lifecycle, not the
///   permanent audit record.
///
/// Consumers that read history after archival — the `archive_will` docs point
/// at the audit trail as a post-release recovery path — must use the off-chain
/// event log instead. That guidance is updated there to match.
pub fn archive_will(env: &Env, will: &Will) {
    // Move will to archived storage (no TTL extension)
    let archival_key = DataKey::ArchivedWill(will.id);
    env.storage().persistent().set(&archival_key, will);

    // Remove from active storage
    let active_key = DataKey::Will(will.id);
    env.storage().persistent().remove(&active_key);
    crate::contract_cache::purge(env, will.id);

    // Remove from owner index, reusing the shared helper so the TTL is bumped
    // consistently with every other removal path (fixes #332).
    remove_owner_index(env, &will.owner, will.id);

    // If the will was in Triggered status, remove it from the global
    // TriggeredWills index so keepers/indexers never see a dangling id
    // pointing at an entry that no longer resolves via load_will (fixes #331).
    if matches!(will.status, WillStatus::Triggered) {
        unindex_triggered_will(env, will.id);
    }

    // Remove from beneficiary indexes
    for beneficiary in will.beneficiaries.iter() {
        remove_beneficiary_index(env, &beneficiary.address, will.id);
    }

    // Drop the per-will auxiliary entries, which `save_will` and
    // `reset_guardian_votes` only clean up while the will is still live. Left
    // behind, they would point at a will that `load_will` can no longer
    // resolve while occupying ledger state for the rest of their TTL (#393).
    //
    // Every guardian on the will is swept, not just the ones the will's vote
    // counters say voted: `reset_guardian_votes` skips the removals entirely
    // when the count is zero, and a will that reached a terminal state through
    // `distribute` or `merge_wills` has had its counters zeroed while vote
    // entries from the cycle that triggered it may still be present. Up to
    // `MAX_GUARDIANS` x 2 removals, and `remove` on an absent key is a no-op.
    for guardian in will.guardians.iter() {
        let address = guardian.address;
        env.storage()
            .persistent()
            .remove(&DataKey::GuardianVote(will.id, address.clone()));
        env.storage()
            .persistent()
            .remove(&DataKey::GuardianCancelVote(will.id, address));
    }

    env.storage()
        .persistent()
        .remove(&DataKey::WillHistory(will.id));
    // The seq counter is just as unreachable as the trail it numbers once
    // the will itself is gone, for the same reasons (#500).
    env.storage()
        .persistent()
        .remove(&DataKey::WillHistorySeq(will.id));
    clear_guardian_vote_expiry_days(env, will.id);
}

/// Records (or overwrites) the amount of `token` still owed to `recipient`
/// from `will_id`, because `distribute`'s transfer to them failed (#459).
pub fn set_failed_payout(
    env: &Env,
    will_id: u64,
    token: &Address,
    recipient: &Address,
    amount: i128,
) {
    let key = DataKey::FailedPayout(will_id, token.clone(), recipient.clone());
    env.storage().persistent().set(&key, &amount);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Reads the amount still owed for `(will_id, token, recipient)`, or `None`
/// if nothing is recorded (never failed, or already retried successfully).
pub fn get_failed_payout(
    env: &Env,
    will_id: u64,
    token: &Address,
    recipient: &Address,
) -> Option<i128> {
    let key = DataKey::FailedPayout(will_id, token.clone(), recipient.clone());
    env.storage().persistent().get(&key)
}

/// Clears a failed-payout record once `retry_failed_payout` has delivered it.
pub fn remove_failed_payout(env: &Env, will_id: u64, token: &Address, recipient: &Address) {
    let key = DataKey::FailedPayout(will_id, token.clone(), recipient.clone());
    env.storage().persistent().remove(&key);
}

/// Reads the owner-configured guardian cooldown (in days) for `will_id`, or
/// `None` if the will still uses the protocol default (#721).
pub fn get_guardian_cooldown_days(env: &Env, will_id: u64) -> Option<u64> {
    env.storage()
        .persistent()
        .get(&DataKey::GuardianCooldownDays(will_id))
}

/// Records the guardian cooldown (in days) for `will_id` (#721).
pub fn set_guardian_cooldown_days(env: &Env, will_id: u64, days: u64) {
    let key = DataKey::GuardianCooldownDays(will_id);
    env.storage().persistent().set(&key, &days);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Allocates and returns the next available time-lock id, starting at `1` (#961).
#[allow(dead_code)] // only used by the disabled `timelock` wiring; see `timelock.rs`
pub fn next_timelock_id(env: &Env) -> u64 {
    let key = DataKey::NextTimelockId;
    let next: u64 = env.storage().instance().get(&key).unwrap_or(0) + 1;
    env.storage().instance().set(&key, &next);
    next
}

/// Reads a pending time-locked operation by id (#961).
#[allow(dead_code)] // only used by the disabled `timelock` wiring; see `timelock.rs`
pub fn get_timelock(env: &Env, timelock_id: u64) -> Option<crate::timelock::TimelockOperation> {
    env.storage()
        .persistent()
        .get(&DataKey::Timelock(timelock_id))
}

/// Persists a pending time-locked operation (#961).
#[allow(dead_code)] // only used by the disabled `timelock` wiring; see `timelock.rs`
pub fn set_timelock(env: &Env, timelock_id: u64, op: &crate::timelock::TimelockOperation) {
    let key = DataKey::Timelock(timelock_id);
    env.storage().persistent().set(&key, op);
    env.storage()
        .persistent()
        .extend_ttl(&key, LIFETIME_THRESHOLD, BUMP_AMOUNT);
}

/// Removes a pending time-locked operation once executed or cancelled (#961).
#[allow(dead_code)] // only used by the disabled `timelock` wiring; see `timelock.rs`
pub fn remove_timelock(env: &Env, timelock_id: u64) {
    env.storage()
        .persistent()
        .remove(&DataKey::Timelock(timelock_id));
}
