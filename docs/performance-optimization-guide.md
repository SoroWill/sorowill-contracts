# Contract Performance Optimization Guide

How to keep `will` contract calls cheap and how to verify it. This guide
complements [`contract-performance-tuning.md`](./contract-performance-tuning.md)
(generic tips), [`RESOURCE_COSTS.md`](./RESOURCE_COSTS.md) (measured profile) and
[`DISTRIBUTE_RESOURCES.md`](./DISTRIBUTE_RESOURCES.md) (payout bound) by tying
them to the contract's actual limits and entry points.

> Commands in this guide were not executed when it was written. Statements marked **(general guidance)** are standard Soroban/Stellar practice, not behaviour confirmed in this repository.

## Gas (resource) optimization tips

- **Rent, not instructions, dominates long-run cost.** `storage.rs` extends a
  will's TTL when it falls under `LIFETIME_THRESHOLD` (30 days of ledgers,
  `DAY_IN_LEDGERS` = 17,280) up to `BUMP_AMOUNT` (60 days). `RESOURCE_COSTS.md`
  shows a `check_in` that must top up rent costs about 4.5x one that does not.
- **Keep lists small.** Caps in `lib.rs`: `MAX_BENEFICIARIES` = 10,
  `MAX_GUARDIANS` = 3, `MAX_TOKENS` = 10. A release makes at most
  `MAX_RELEASE_PAYOUTS` (= 10 x 10) beneficiary transfers.
- **Prefer narrow updates.** `update_beneficiaries` with a shares-only change
  touches far fewer entries than a full replacement (155,492 vs 501,292
  instructions in the committed profile, which also rewrites indexes).
- **Avoid pointless writes.** Removals that change nothing do not write
  (`RESOURCE_COSTS.md`, "Tuning applied"). Contributors should keep this property.
- **Read-only calls are cheap.** `get_will`, `get_will_status`,
  `get_time_until_deadline` are reads; simulate them instead of submitting.
- **Simulate before submitting (general guidance).** RPC simulation gives the
  exact resource footprint for a real transaction; the repo profile is an estimate.

## Batching strategies

| Need | Entry point | Limit (confirmed in code/docs) |
|---|---|---|
| Check in many wills | `batch_check_in` / `batch_check_in_each` | `MAX_BATCH_CHECK_IN` = 50 ids (`batch_check_in_limit.rs`); more fails with `BatchTooLarge` |
| Create many wills | `batch_create_wills` | 10 wills per call (`CONTRACT_STRESS_TESTS.md`); larger fails with `BatchTooLarge` |
| Read many wills | `get_wills` | `MAX_GET_WILLS_IDS` = 50 ids |
| List by owner/beneficiary/status | `get_wills_by_owner`, `get_wills_by_beneficiary`, `get_wills_by_owner_and_status` | pages of at most `MAX_PAGE_SIZE` = 50 |
| Walk triggered wills | `get_triggered_wills(cursor, limit)` | cursor-based; bad cursor gives `InvalidCursor` |
| History | `get_will_history_page` | `MAX_HISTORY_ENTRIES` = 50 retained |

Guidance: batch on the owner side (one auth, one transaction) up to the limits
above, and page reads rather than requesting everything. Batches are atomic
(see `EVENT_ATOMICITY.md`); use `batch_check_in_each` if you need per-id results.
Whether a maximum-size batch fits current network limits is not measured by the
repo (`CONTRACT_STRESS_TESTS.md`), so simulate it first.

## Caching techniques

- **Off-chain (general guidance):** cache immutable or slow-changing values such
  as `get_contract_version` (compiled into the Wasm, immutable after deploy) and
  the contract spec (`spec/`, `scripts/export-spec.sh`).
- **Event-fed cache:** keep an indexer-built view of wills from the events in
  [`EVENTS.md`](./EVENTS.md) (`created`, `checkin`, `triggered`, `released`, ...) and
  refresh a single will with `get_will` only when an event names it. This avoids
  polling the paged list calls, which cost one read per will listed.
- **Deadlines:** compute the next check-in locally from the `checkin` event's
  `next_deadline` instead of calling `get_time_until_deadline` repeatedly.
- **Do not cache** `get_protocol_stats` across state changes if you rely on it for
  alerts; see the monitoring guide's health section.

## Benchmarking guide

Repo tooling that exists:

1. `cargo test -p will --lib profile -- --nocapture` prints the per-entry-point
   resource table (instructions, entries read/written, bytes, rent, fee) from
   `contracts/will/src/profile.rs`.
2. `scripts/check_resource_costs.sh` regenerates that table and fails if it
   differs from the "Current profile" table in `docs/RESOURCE_COSTS.md`.
3. `contracts/will/src/gas_benchmark_test.rs` has per-call benchmarks
   (create, confirm, check_in, cancel, distribute).
4. `cargo test -p will --test stress -- --nocapture` runs the stress scenarios.

Procedure: record a baseline on `main`, apply the change, rerun (1), compare per
entry point, and if numbers move, update the table in `RESOURCE_COSTS.md` in the
same PR. Caveats from that doc: the contract runs natively in the profile, so Wasm
loading cost is missing from `instructions`; ledger-entry counts and byte sizes
are unaffected. Use exact diffs, not tolerances: the profile is deterministic.

## Checklist

- [ ] Lists within caps; batches within the limits above.
- [ ] No new write on a no-op path; no new index touch on hot paths (`check_in`, `get_will`).
- [ ] Profile rerun and `scripts/check_resource_costs.sh` clean.
- [ ] Real transaction simulated on testnet before mainnet (general guidance).
