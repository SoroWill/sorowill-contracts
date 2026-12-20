# Best Practices Guide

A role-oriented companion to `docs/BEST_PRACTICES.md` (which lists per-topic
rules). Statements marked **(code)** are confirmed in `contracts/will/src/`;
statements marked **(general)** are generic operational advice, not
contract behavior.

## Will creators

- **Pick periods so the grace period is shorter than the check-in period.**
  `check_in` panics with `InvalidPeriod` otherwise. Both are bounded by
  `MAX_PERIOD_DAYS` (3,650). (code)
- **Keep allocations simple.** At most 10 beneficiaries and 10 tokens
  (`MAX_BENEFICIARIES`, `MAX_TOKENS`). Percentages must total exactly
  10,000 bps. (code) See `docs/BENEFICIARY_PRECISION.md` for rounding.
- **Set the keeper bounty deliberately.** It is capped at
  `MAX_KEEPER_BOUNTY_BPS` (100 = 1%); `None` means 0, so nobody is paid
  to call `release_inheritance` unless you opt in. (code)
- **Use hashed beneficiaries for privacy** and read
  `docs/HASHED_BENEFICIARY_SALT_GUIDANCE.md` first.
- **Test with a small amount first.** (general)

## Owners

- **Check in well before the deadline.** Choose a check-in cadence of at most
  half of the period so one missed run does not trigger the will. (general)
  Use `get_time_until_deadline` to read the remaining time. (code)
- **Batch your check-ins.** `batch_check_in` accepts up to 50 IDs, rejects
  duplicates and applies all-or-nothing. (code)
- **Set a delegate** with `set_delegate` as a backup check-in key. (code)
- **If triggered, act in the grace period.** `emergency_checkin` returns the
  will to `Active`; once the grace period has elapsed, only release is
  possible. (code)
- **Run `migrate_will` after upgrades.** (code)

## Guardians

- Choose independent guardians; a quorum of weights is needed to trigger and
  votes expire. (code; see `docs/BEST_PRACTICES.md`)
- Guardians should have monitoring on the owner's will so they can use
  `guardian_cancel_trigger` when a trigger is spurious. (general)

## Keepers

- Watch `trigger_will` eligibility and `release_inheritance` timing. Release
  succeeds only once `now >= grace deadline`. (code)
- Expect calls to fail when another keeper got there first
  (`AlreadyReleased`, wrong status). Treat these as benign. (code/general)
- Poll with pagination: page size is capped at 50 (`MAX_PAGE_SIZE`). (code)

## Integrators

- Subscribe to events (`docs/EVENTS.md`) instead of polling storage.
- Use `get_contract_version` to gate client behavior on upgrades. (code)
- Handle `WillError` codes explicitly; `try_*` client methods return them.
  (code)
- Cursors for `get_wills_by_owner` / `get_wills_by_beneficiary` are will IDs;
  pass the last ID of a page as the next cursor (see
  `docs/PAGINATION_CONSISTENCY.md`). (code)
- Budget resources using `docs/RESOURCE_COSTS.md` and
  `docs/CONTRACT_PROFILING.md`.

## Security hygiene

See `docs/security-hardening.md`, `docs/SECURITY_AUDIT_CHECKLIST.md` and
`SECURITY.md`. The helpers in `contracts/will/src/will_hardening.rs` are
read-only `hd_*` checks for tests and tooling. (code)

## Example: a cautious setup

```text
create_will(
  owner, tokens = [(USDC, 1_000_0000000)],
  beneficiaries = [A: 6000 bps, B: 4000 bps],
  checkin_period_days = 30, grace_period_days = 7,
  guardians = [G1, G2, G3], guardian_threshold = 2,
  keeper_bounty_bps = Some(50), confirmation_delay_seconds = 0)
set_delegate(will_id, owner, Some(backup_key))
```

The parameters follow the `create_will` signature in `lib.rs`. This example
was not executed.

## Related

`docs/faq.md`, `docs/troubleshooting.md`, `docs/CONTRACT_STRESS_TESTS.md`.
