# Frequently Asked Questions

Answers below are taken from `contracts/will/src/` and the existing docs.
Constants are quoted from the source at the time of writing; if a value here
disagrees with the code, the code wins. Please update this file when a
constant or behavior it mentions changes.

## The basics

### What is a will?

A will is an on-chain record (`Will`, in `contracts/will/src/types.rs`) that
locks one or more tokens, lists beneficiaries and their allocations, and pays
them out if the owner stops checking in. It is created with `create_will`
(or up to 10 at a time with `batch_create_wills`).

### Who can check in for me?

The owner, or a delegate the owner set with `set_delegate`. `check_in` calls
`assert_owner_or_delegate`. `batch_check_in` is owner-only.

### How many beneficiaries and tokens can a will have?

`MAX_BENEFICIARIES` is 10 and `MAX_TOKENS` is 10 (`lib.rs`). Percentage
allocations must sum to exactly 10,000 basis points
(see `docs/BENEFICIARY_PRECISION.md`).

### What are the allowed periods?

The check-in period is bounded by `MAX_PERIOD_DAYS` (3,650 days). The grace
period must be shorter than the check-in period; `check_in` panics with
`InvalidPeriod` otherwise.

## Check-ins and missed deadlines

### What happens if I miss a check-in?

Nothing moves funds by itself. After the deadline, anyone can call
`trigger_will`, which moves the will from `Active` to `Triggered` and starts
the grace period. See `docs/STATUS_TRANSITIONS.md`.

### Can I recover after a will is triggered?

Yes, during the grace period the owner can call `emergency_checkin`, which
returns the will to `Active`. Guardians can also cancel a trigger
(`guardian_cancel_trigger`).

### When can funds be released?

`release_inheritance` requires status `Triggered` and the grace period to have
fully elapsed (`now >= grace deadline`). The boundary second belongs to the
owner's `emergency_checkin`, so only one of the two is valid at any
timestamp (comment in `release_inheritance`, issue #442/#354).

### Can a will be released twice?

No. A released or settled will fails with `AlreadyReleased`, and
`release_inheritance` holds a per-will lock while it runs.

## Guardians

### What do guardians do?

Guardians can vote to trigger a will (`guardian_trigger`) and can cancel a
trigger. Weights and a threshold determine quorum; stale votes expire. See
`docs/BEST_PRACTICES.md` ("Guardian Security").

## Fees and keepers

### Is there a fee?

There is no protocol fee in the code reviewed. The only payment to a caller is
the optional keeper bounty, set per will with `keeper_bounty_bps` at creation.
Values above `MAX_KEEPER_BOUNTY_BPS` (100, i.e. 1%) are rejected with
`KeeperBountyExceedsMax`. If you pass `None` the bounty is 0.

## When things go wrong

### A payout failed. What now?

A payout that cannot be made rolls the whole release back (#643). For
recoverable transfer failures there is `retry_failed_payout`. See
`docs/troubleshooting.md` and the `WillError` enum in `errors.rs`.

### Can I cancel a will?

The owner can call `cancel_will`. `Cancelled` and `Settled` are terminal
states (`docs/BEST_PRACTICES.md`, "Status Validation").

## Upgrades and migration

### How do I migrate a will after a contract upgrade?

Call `migrate_will(will_id, owner)`; it requires the owner's auth and panics
with `NotOwner` or `WillNotFound` otherwise. `get_contract_version` returns
the contract version. Schema logic lives in `migration.rs`.

## Limits at a glance

| Limit | Value | Where |
| --- | --- | --- |
| Beneficiaries per will | 10 | `MAX_BENEFICIARIES` |
| Tokens per will | 10 | `MAX_TOKENS` |
| Check-in period | up to 3,650 days | `MAX_PERIOD_DAYS` |
| Keeper bounty | up to 100 bps | `MAX_KEEPER_BOUNTY_BPS` |
| IDs in `batch_check_in` | 50 | `MAX_BATCH_CHECK_IN` |
| Page size | 50 | `MAX_PAGE_SIZE` (`storage.rs`) |
| Wills per owner/beneficiary index | 1,000 | `MAX_WILLS_PER_INDEX` |
| Wills per `batch_create_wills` | 10 | `docs/CONTRACT_STRESS_TESTS.md` |

## More reading

- `docs/BEST_PRACTICES.md`
- `docs/security-hardening.md`
- `docs/EVENTS.md`
- `docs/RESOURCE_COSTS.md`
- `docs/CONTRACT_STRESS_TESTS.md`
- `SECURITY.md`
