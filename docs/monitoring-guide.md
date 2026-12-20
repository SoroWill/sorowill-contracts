# Contract Monitoring Guide

What to watch on a deployed `will` contract, built from the events and
read-only entry points that exist in the code. Complements the short monitoring
section in [`security-hardening.md`](./security-hardening.md) and the error lookup
in [`troubleshooting.md`](./troubleshooting.md). The event reference is
[`EVENTS.md`](./EVENTS.md).

> Commands in this guide were not executed when it was written. Statements marked **(general guidance)** are standard Soroban/Stellar practice, not behaviour confirmed in this repository. The repo ships no monitoring service, dashboards or alert rules; this guide
describes how to build them. Thresholds are for you to choose.

## Metrics to track

From contract state (read-only calls):

| Call | Fields | Use |
|---|---|---|
| `health_check` | `contract_version`, `status` (`Healthy`/`Degraded`), `active_will_count`, `stats_consistent`, `alert` | Primary liveness/consistency probe; `alert` is true on any non-healthy status |
| `get_protocol_stats` | `active_will_count`, `total_locked_by_token` | Funds locked per token |
| `audit_protocol_stats` | `stored`, `computed`, `consistent` | Pinpoint which counter drifted (recomputes from every will, so run it sparingly) |
| `verify_will_state(will_id)` | list of issue symbols | Per-will invariant check |
| `get_triggered_wills(cursor, limit)` | will ids | Wills awaiting release |
| `get_time_until_deadline(will_id)` | seconds or none | Wills near their deadline |

From events (topics in `EVENTS.md`): counts per topic over time (`created`,
`checkin`, `triggered`, `released`, `cancelled`, `topup`), `payfail` /
`payout_retried` (failed and retried payouts, data `(token, recipient, amount)`),
`bounty`, `gvote`/`gcvote`/`gcancel` (guardian activity), `migrated`.
Derived: triggered-but-unreleased age, failed-payout backlog (`payfail` minus
retries), check-ins per day.

General guidance: also track RPC availability, transaction success rate and the
contract's ledger-entry TTL (storage extends at 30-day threshold, 60-day bump, see
`RESOURCE_COSTS.md`).

## Alerting setup

Suggested alerts, each tied to a confirmed signal:

- **Critical:** `health_check.alert == true` or `stats_consistent == false`; `payfail`
  event; `get_contract_version` differing from the version you deployed (git tag).
- **Warning:** a will stays in the triggered list beyond your chosen window with no
  `released`; unexplained drop in `total_locked_by_token`; spike in failed
  invocations of one error code (see `errors.rs`).
- **Info:** `migrated`, `renounce`, `merged` events.

Mechanics **(general guidance)**: poll an RPC endpoint (`getEvents` filtered by
contract ID and topic) and simulate `health_check` on a schedule, then forward
to your alerting stack (Prometheus/Alertmanager, PagerDuty, etc.; none are
configured in this repo). Keep the incident steps in `security-hardening.md` section 4.

## Dashboard creation

1. Ingest events into a store keyed by `will_id` and topic, with ledger time.
2. Panels: active wills and locked balance per token (from `get_protocol_stats`);
   event rate per topic; triggered-awaiting-release table; failed-payout backlog;
   health status and contract version; deadline histogram from `checkin`
   `next_deadline`.
3. Refresh state panels by polling; drive history panels from events, since event
   data in `EVENTS.md` already carries amounts and deadlines.
4. Reconcile periodically: compare the event-derived locked totals with
   `get_protocol_stats`.

## Troubleshooting logs

- Failed invocations roll back all writes and events, so there is no event for a
  failure; find it from the transaction result and map the error code to
  `errors.rs` / the README error table (e.g. `WillNotFound` = 1, `DuplicateWillId` = 48,
  `BatchTooLarge` = 41, `TokenTransferFailed` = 65, `ReleaseInProgress` = 67).
- `payfail` seen: inspect token/recipient (trustline, blacklisting, frozen
  account **(general guidance)**), fix, then call `retry_failed_payout(will_id, token,
  recipient)`; `NoFailedPayout` means nothing is recorded.
- `Degraded` / `consistent == false`: run `audit_protocol_stats` to see which
  counter drifted, then `repair_protocol_stats`. See `audit_protocol_stats_test.rs`.
- Suspect one will: `verify_will_state`, then `get_will_history` /
  `get_will_history_page` for its status transitions (50 retained).
- Version doubts: compare `get_contract_version` with the tag; `scripts/deploy-testnet.sh`
  performs the same check at deploy time.
