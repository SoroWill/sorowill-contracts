// Uses `Events::publish` (topics, data) rather than the `#[contractevent]`
// macro soroban-sdk 28 prefers, so every event here keeps its original,
// already-deployed topic/data shape. Migrating to the macro is a deliberate,
// separate effort, not a side effect of a merge-damage cleanup.
#![allow(deprecated)]

//! Contract events published by SoroWill.
//!
//! Every state-changing entry point publishes exactly one event so that
//! off-chain indexers (such as the SoroWill SDK/app) can reconstruct will
//! history without re-simulating transactions. That includes the guardian
//! consent transitions ([`guardian_accepted_role`] and
//! [`guardian_rejected_role`]) and guardian voting activity
//! ([`guardian_voted`] for trigger votes and [`guardian_cancel_voted`] for
//! cancel-trigger votes).

use soroban_sdk::{symbol_short, Address, Bytes, Env, Symbol, Vec};

use crate::types::{Beneficiary, Guardian};

/// Published when a new will is created.
///
/// `token_count` is the number of distinct tokens locked at creation time.
///
/// The final tuple element is the creation timestamp (ledger Unix seconds)
/// (#726), so the audit trail records when each will was created without a
/// follow-up `get_will` call.
///
/// `beneficiaries` is the *full* beneficiary list (address + allocation
/// pairs), not just a count, so an off-chain indexer can reconstruct who a
/// will's beneficiaries are directly from this event, without a follow-up
/// `get_will` call.
///
/// # Payload size tradeoff
///
/// A will is capped at `MAX_BENEFICIARIES` (10) entries by contract
/// validation before this event is ever published, so the list here is
/// always bounded to at most 10 `(Address, Allocation)` pairs — comfortably
/// inside Soroban's per-event payload limit. If `MAX_BENEFICIARIES` is ever
/// raised substantially, this event would need to either truncate the list
/// (documenting that indexers must fall back to `get_will` for the
/// remainder) or split into multiple events; at the current cap, full
/// fidelity is cheap enough that neither is necessary.
pub fn will_created(
    env: &Env,
    will_id: u64,
    owner: &Address,
    token_count: u32,
    beneficiaries: &Vec<Beneficiary>,
    checkin_deadline: u64,
) {
    env.events().publish(
        (symbol_short!("created"), will_id),
        (
            owner.clone(),
            token_count,
            beneficiaries.clone(),
            checkin_deadline,
            env.ledger().timestamp(),
        ),
    );
}

/// Published when the owner confirms a pending will, moving it to Active (issue #43).
pub fn will_confirmed(env: &Env, will_id: u64, owner: &Address) {
    env.events()
        .publish((symbol_short!("confirmed"), will_id), owner.clone());
}

/// Published when the owner checks in, resetting the check-in deadline.
pub fn check_in(env: &Env, will_id: u64, owner: &Address, next_deadline: u64) {
    env.events().publish(
        (symbol_short!("checkin"), will_id),
        (owner.clone(), next_deadline),
    );
}

/// Published when a will is triggered after a missed check-in (#697).
///
/// Emits `("triggered", will_id)` with `grace_period_ends` so off-chain
/// monitors and indexers can track trigger transitions without polling.
pub fn will_triggered(
    env: &Env,
    will_id: u64,
    grace_period_ends: u64,
    triggered_at: u64,
    caller: &Option<Address>,
) {
    env.events().publish(
        (symbol_short!("triggered"), will_id),
        (grace_period_ends, triggered_at, caller.clone()),
    );
}

/// Published when the owner emergency-checks-in during the grace period,
/// cancelling the trigger.
///
/// Topics: `("emerg", will_id)`.
/// Data: `(owner, next_deadline, timestamp)`, where `timestamp` is the ledger
/// time at which the emergency check-in was accepted (issue #733). The
/// timestamp is appended after `next_deadline` so existing positional
/// decoders of the first two fields keep working.
pub fn emergency_checkin(
    env: &Env,
    will_id: u64,
    owner: &Address,
    next_deadline: u64,
    timestamp: u64,
) {
    env.events().publish(
        (symbol_short!("emerg"), will_id),
        (owner.clone(), next_deadline, timestamp),
    );
}

/// Published when inheritance is released to all beneficiaries.
///
/// Data: `(token_count, beneficiaries_count, released_at, payouts)`.
/// - `token_count` is the number of distinct tokens distributed.
/// - `released_at` is the ledger timestamp of the release.
/// - `payouts` lists every planned beneficiary share as
///   `(beneficiary, token, amount)`, one entry per non-zero share, so an audit
///   trail can reconstruct exactly what each beneficiary was owed. Amounts are
///   the planned payouts; any transfer that could not be sent is recorded
///   separately for retry (see `retry_failed_payout`).
pub fn inheritance_released(
    env: &Env,
    will_id: u64,
    token_count: u32,
    beneficiaries_count: u32,
    released_at: u64,
    payouts: &Vec<(Address, Address, i128)>,
) {
    env.events().publish(
        (symbol_short!("released"), will_id),
        (
            token_count,
            beneficiaries_count,
            released_at,
            payouts.clone(),
        ),
    );
}

/// Published when a token share is distributed to a beneficiary during
/// `release_inheritance` / `distribute` (#698).
pub fn tokens_distributed(
    env: &Env,
    will_id: u64,
    token: &Address,
    beneficiary: &Address,
    amount: i128,
) {
    env.events().publish(
        (symbol_short!("distrib"), will_id),
        (token.clone(), beneficiary.clone(), amount),
    );
}

/// Published when the owner cancels the will and withdraws all token balances.
///
/// `token_count` is the number of distinct tokens refunded.
pub fn will_cancelled(env: &Env, will_id: u64, owner: &Address, token_count: u32) {
    env.events().publish(
        (symbol_short!("cancelled"), will_id),
        (owner.clone(), token_count),
    );
}

/// Published when the owner updates the beneficiary list.
///
/// `beneficiary_count` is the number of entries in the new list, and
/// `beneficiaries` is the full new list (address + basis-point pairs), so
/// off-chain indexers can reconstruct the new split without a follow-up
/// `get_will` call. Kept under Soroban's per-event size limits by relying on
/// `MAX_BENEFICIARIES` (currently 10), which bounds the list length.
pub fn beneficiaries_updated(
    env: &Env,
    will_id: u64,
    owner: &Address,
    beneficiary_count: u32,
    beneficiaries: &Vec<Beneficiary>,
) {
    env.events().publish(
        (symbol_short!("benefup"), will_id),
        (owner.clone(), beneficiary_count, beneficiaries.clone()),
    );
}

/// Published whenever a will's beneficiary list is replaced, by
/// [`crate::WillContract::update_beneficiaries`] or the beneficiary branch of
/// [`crate::WillContract::update_will_settings`] (#718).
///
/// Topics: `("beneficiary_updated", will_id)`.
/// Data: `(will_id, owner, timestamp, old_beneficiaries, new_beneficiaries)`,
/// where `timestamp` is the ledger time of the change and both lists are full
/// `(Address, Allocation)` lists, so an indexer can see exactly what changed
/// without a follow-up `get_will` call. Each list is bounded by
/// `MAX_BENEFICIARIES`.
///
/// Distinct from [`beneficiaries_updated`] (`benefup`), which carries only the
/// new list and no history.
pub fn beneficiary_updated(
    env: &Env,
    will_id: u64,
    owner: &Address,
    old_beneficiaries: &Vec<Beneficiary>,
    new_beneficiaries: &Vec<Beneficiary>,
) {
    env.events().publish(
        (Symbol::new(env, "beneficiary_updated"), will_id),
        (
            will_id,
            owner.clone(),
            env.ledger().timestamp(),
            old_beneficiaries.clone(),
            new_beneficiaries.clone(),
        ),
    );
}

/// Published when the owner updates the guardian list.
///
/// `guardians` is the full new guardian list (address + weight pairs), so
/// off-chain indexers can learn the new set without a follow-up `get_will`
/// call, mirroring [`beneficiaries_updated`].
pub fn guardians_updated(env: &Env, will_id: u64, owner: &Address, guardians: &Vec<Guardian>) {
    env.events().publish(
        (symbol_short!("guardup"), will_id),
        (owner.clone(), guardians.clone()),
    );
}

/// Audit-trail event published alongside every guardian-list replacement
/// (`update_guardians`, `update_guardians_weighted`, and the guardian branch of
/// `update_will_settings`) (#719).
///
/// Unlike [`guardians_updated`], which only carries the new list, this event
/// records the `old_guardians` that were removed as well as the `new_guardians`
/// that replaced them, so an auditor can reconstruct the change without
/// replaying history. The ledger timestamp is included so each change is
/// time-stamped on-chain.
pub fn guardian_updated(
    env: &Env,
    will_id: u64,
    owner: &Address,
    old_guardians: &Vec<Guardian>,
    new_guardians: &Vec<Guardian>,
) {
    let timestamp = env.ledger().timestamp();
    env.events().publish(
        (Symbol::new(env, "guardian_updated"), will_id),
        (
            will_id,
            owner.clone(),
            old_guardians.clone(),
            new_guardians.clone(),
            timestamp,
        ),
    );
}

/// Published when the owner closes a Released will, marking it Settled.
pub fn will_closed(env: &Env, will_id: u64, owner: &Address) {
    env.events()
        .publish((symbol_short!("closed"), will_id), owner.clone());
}

/// Published when the owner tops up a specific token's balance in the will.
pub fn top_up(
    env: &Env,
    will_id: u64,
    owner: &Address,
    token: &Address,
    amount: i128,
    new_balance: i128,
) {
    env.events().publish(
        (symbol_short!("topup"), will_id),
        (owner.clone(), token.clone(), amount, new_balance),
    );
}

/// Published after a successful top-up.
pub fn will_funded(env: &Env, will_id: u64, owner: &Address, token: &Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "will_funded"), will_id),
        (
            owner.clone(),
            token.clone(),
            amount,
            env.ledger().timestamp(),
        ),
    );
}

/// Published each time a guardian votes to trigger an early release (#699).
///
/// Topics: `("gvote", will_id)`.
/// Data: `(guardian, weight, total_weight)` where `weight` is the voting
/// guardian's weight and `total_weight` is the accumulated live vote weight
/// after recording this vote.
pub fn guardian_voted(env: &Env, will_id: u64, guardian: &Address, weight: u32, total_weight: u32) {
    env.events().publish(
        (symbol_short!("gvote"), will_id),
        (guardian.clone(), weight, total_weight),
    );
}

/// Published each time a guardian votes to cancel a trigger (return to Active) (#699).
///
/// Topics: `("gcvote", will_id)`.
/// Data: `(guardian, weight, total_weight)`.
pub fn guardian_cancel_voted(
    env: &Env,
    will_id: u64,
    guardian: &Address,
    weight: u32,
    total_weight: u32,
) {
    env.events().publish(
        (symbol_short!("gcvote"), will_id),
        (guardian.clone(), weight, total_weight),
    );
}

/// Published when guardian cancel-trigger votes reach quorum and the will is
/// returned to `Active` status with a fresh check-in deadline.
pub fn guardian_cancelled_trigger(env: &Env, will_id: u64, guardian: &Address, next_deadline: u64) {
    env.events().publish(
        (symbol_short!("gcancel"), will_id),
        (guardian.clone(), next_deadline),
    );
}

/// Published when two wills are merged into one.
///
/// `beneficiaries` is the surviving will's full post-merge beneficiary list
/// (address + allocation pairs, already proportionally recalculated), so an
/// off-chain indexer can reconstruct the new split directly from this event
/// without a follow-up `get_will` call. Bounded by `MAX_BENEFICIARIES`.
pub fn wills_merged(
    env: &Env,
    surviving_will_id: u64,
    consumed_will_id: u64,
    owner: &Address,
    new_balance: i128,
    beneficiaries: &Vec<Beneficiary>,
) {
    env.events().publish(
        (symbol_short!("merged"), surviving_will_id),
        (
            owner.clone(),
            consumed_will_id,
            new_balance,
            beneficiaries.clone(),
        ),
    );
}

/// Published when a will is migrated to a new schema version.
///
/// Topics: `("migrated", will_id)`.
/// Data: `(owner, from_version, to_version, timestamp)`, where `from_version`
/// and `to_version` are storage schema versions (see the "Migration event"
/// section of `docs/EVENTS.md`) and `timestamp` is the ledger time at which
/// the migration was applied (#712).
pub fn will_migrated(env: &Env, will_id: u64, owner: &Address, from_version: u32, to_version: u32) {
    let timestamp = env.ledger().timestamp();
    env.events().publish(
        (symbol_short!("migrated"), will_id),
        (owner.clone(), from_version, to_version, timestamp),
    );
}

/// Published when a will is cloned from a template.
pub fn will_cloned(env: &Env, source_id: u64, new_id: u64, owner: &Address) {
    env.events().publish(
        (symbol_short!("cloned"), new_id),
        (source_id, owner.clone()),
    );
}

/// Published when a batch of wills is created in a single transaction.
pub fn batch_created(env: &Env, owner: &Address, will_ids: &soroban_sdk::Vec<u64>) {
    env.events()
        .publish((symbol_short!("batch"), owner.clone()), will_ids.clone());
}

/// Published when a Released or Cancelled will is archived.
///
/// Topics: `("archived", will_id)`.
/// Data: `(owner, timestamp, reason)` where `timestamp` is the ledger time of
/// archival and `reason` is the terminal status the will was archived from:
/// `"released"` or `"cancelled"`. After this event the will no longer appears
/// in `get_will`, `get_wills_by_owner` or `get_wills_by_beneficiary`.
pub fn will_archived(env: &Env, will_id: u64, owner: &Address, timestamp: u64, reason: Symbol) {
    env.events().publish(
        (symbol_short!("archived"), will_id),
        (owner.clone(), timestamp, reason),
    );
}

/// Published when the owner updates the check-in or grace periods.
pub fn periods_updated(
    env: &Env,
    will_id: u64,
    owner: &Address,
    new_checkin_period_days: u64,
    new_grace_period_days: u64,
    next_deadline: u64,
) {
    env.events().publish(
        (symbol_short!("periodu"), will_id),
        (
            owner.clone(),
            new_checkin_period_days,
            new_grace_period_days,
            next_deadline,
        ),
    );
}

/// Published when a beneficiary renounces their inheritance share.
///
/// `beneficiaries` is the will's full post-renunciation beneficiary list
/// (address + allocation pairs, already redistributed), so an off-chain
/// indexer can reconstruct the new split directly from this event without a
/// follow-up `get_will` call. Bounded by `MAX_BENEFICIARIES`.
///
/// `trigger_time` is the will's grace-cycle context at the moment of
/// renunciation: `Some(timestamp)` if the will was `Triggered` (identifying
/// which grace cycle the renunciation applies to), or `None` if it was still
/// `Active`. Without this, a renunciation emitted during a grace period could
/// not be distinguished from one made before the will was ever triggered,
/// making it impossible to reconstruct the effective payout split from the
/// event alone (#487). Renunciation is irreversible once this event is
/// emitted — the redistribution it describes has already been applied to the
/// will's stored beneficiary list.
pub fn beneficiary_renounced(
    env: &Env,
    will_id: u64,
    beneficiary: &Address,
    owner: &Address,
    beneficiaries: &Vec<Beneficiary>,
    trigger_time: Option<u64>,
) {
    env.events().publish(
        (symbol_short!("renounce"), will_id),
        (
            beneficiary.clone(),
            owner.clone(),
            beneficiaries.clone(),
            trigger_time,
        ),
    );
}

/// Published when multiple will settings (beneficiaries, guardians, periods) are updated atomically
/// via [`crate::WillContract::update_will_settings`].
///
/// `update_fields` is a `Vec<Symbol>` listing every field that was changed in this call.
/// The possible symbols are:
///
/// | Symbol     | Meaning                              |
/// |------------|--------------------------------------|
/// | `"benef"`  | Beneficiary list was replaced        |
/// | `"guard"`  | Guardian list was replaced           |
/// | `"checkin"`| Check-in period (days) was changed   |
/// | `"grace"`  | Grace period (days) was changed      |
///
/// This is the **canonical** way to detect which fields changed when using the composite
/// entry point. Inspect `update_fields` for `"guard"` to detect a guardian change made
/// through `update_will_settings`.
///
/// When a guardian change is included, this event is emitted **together with**
/// [`guardians_updated`] so that off-chain consumers subscribed to the dedicated
/// `"guardup"` topic receive the notification consistently, regardless of which
/// entry point (`update_guardians` or `update_will_settings`) made the change.
pub fn will_settings_updated(
    env: &Env,
    will_id: u64,
    owner: &Address,
    update_fields: &Vec<Symbol>,
) {
    env.events().publish(
        (symbol_short!("setupd"), will_id),
        (owner.clone(), update_fields.clone()),
    );
}

/// Published when a keeper bounty is paid for calling trigger_will or release_inheritance.
pub fn keeper_bounty_paid(env: &Env, will_id: u64, keeper: &Address, amount: i128) {
    env.events()
        .publish((symbol_short!("bounty"), will_id), (keeper.clone(), amount));
}

/// Published when part of a released will's balance had no beneficiary left to
/// receive it and was refunded to the owner instead (issue #383).
///
/// This only happens on a `FixedAmount`-only will (no `Allocation::Percentage`
/// beneficiaries), which `assert_valid_allocations` deliberately allows to be
/// under-allocated: the fixed amounts are paid out of the primary token and
/// whatever is left over — including the whole balance of any secondary token,
/// since fixed amounts are denominated in the primary token only — is returned
/// to the owner rather than left stranded in the contract.
pub fn leftover_refunded(env: &Env, will_id: u64, token: &Address, owner: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("lftback"), will_id),
        (token.clone(), owner.clone(), amount),
    );
}

/// Published when a will is split into two independent wills (issue #45).
///
/// `split_amount` is the amount moved of the *primary* (first) token in a
/// multi-token split; it does not reflect amounts moved of any secondary
/// tokens. An indexer that needs the full per-token breakdown of the new
/// child will (`new_id`) must fall back to `get_will`.
pub fn will_split(env: &Env, original_id: u64, new_id: u64, owner: &Address, split_amount: i128) {
    env.events().publish(
        (symbol_short!("split"), original_id),
        (new_id, owner.clone(), split_amount),
    );
}

/// Published when a hashed-beneficiary reveals their pre-image and claims
/// their share (issue #46).
pub fn hashed_claimed(env: &Env, will_id: u64, claimant: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("hclaim"), will_id),
        (claimant.clone(), amount),
    );
}

/// Published when the owner adds a hashed beneficiary commitment to a will
/// (issue #185). Without this, off-chain indexers reconstructing will state
/// purely from events would silently miss every hashed beneficiary.
///
/// It has its own topic, separate from the regular beneficiary event, so an
/// indexer can tell a hashed beneficiary apart from a regular one (#651).
pub fn hashed_beneficiary_added(
    env: &Env,
    will_id: u64,
    owner: &Address,
    commitment: &Bytes,
    percentage: u32,
) {
    env.events().publish(
        (symbol_short!("hadd"), will_id),
        (owner.clone(), commitment.clone(), percentage),
    );
}

/// Published when the owner sets or replaces the delegate address that may
/// call `check_in` on their behalf.
pub fn delegate_set(env: &Env, will_id: u64, owner: &Address, delegate: &Address) {
    env.events().publish(
        (symbol_short!("delegset"), will_id),
        (owner.clone(), delegate.clone()),
    );
}

/// Published when the owner clears the will's delegate address.
pub fn delegate_cleared(env: &Env, will_id: u64, owner: &Address) {
    env.events()
        .publish((symbol_short!("delegclr"), will_id), owner.clone());
}

/// Published when a named guardian accepts their role via `accept_guardian_role`.
///
/// Consent is what gates a guardian's `guardian_trigger` vote, so without this
/// event an indexer rebuilding state from events alone cannot tell when a
/// guardian became eligible to vote.
pub fn guardian_accepted_role(env: &Env, will_id: u64, guardian: &Address) {
    env.events()
        .publish((symbol_short!("gaccept"), will_id), guardian.clone());
}

/// Published when a named guardian rejects their role via `reject_guardian_role`.
///
/// A rejected guardian can no longer vote, so this is the event an indexer
/// needs in order to drop them from its set of eligible voters.
pub fn guardian_rejected_role(env: &Env, will_id: u64, guardian: &Address) {
    env.events()
        .publish((symbol_short!("greject"), will_id), guardian.clone());
}

/// Published when a batch check-in resets the deadline for multiple wills in
/// a single transaction.
pub fn batch_checkin(env: &Env, owner: &Address, will_ids: &Vec<u64>, count: u32) {
    env.events().publish(
        (symbol_short!("batchchk"), owner.clone()),
        (will_ids.clone(), count),
    );
}

/// Published when `distribute` cannot deliver `amount` of `token` to
/// `recipient` — the transfer itself failed rather than panicking the whole
/// release (#459). The amount is recorded in storage and can be delivered
/// later via `retry_failed_payout`; every other beneficiary and token in the
/// same `distribute` call is unaffected.
pub fn payout_failed(env: &Env, will_id: u64, token: &Address, recipient: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("payfail"), will_id),
        (token.clone(), recipient.clone(), amount),
    );
}

/// Published when `retry_failed_payout` successfully delivers a previously
/// failed payout (#459).
pub fn payout_retried(env: &Env, will_id: u64, token: &Address, recipient: &Address, amount: i128) {
    env.events().publish(
        (symbol_short!("payretry"), will_id),
        (token.clone(), recipient.clone(), amount),
    );
}
