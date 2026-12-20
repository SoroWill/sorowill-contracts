# Will Hardening Notes

Supplements `docs/security-hardening.md` and
`docs/SECURITY_AUDIT_CHECKLIST.md`; it does not replace them.

## What was added

`contracts/will/src/will_hardening.rs` adds pure, read-only `hd_*` helpers
(no entrypoints, no storage access, no new errors or events):

| Helper | Purpose |
| --- | --- |
| `hd_checked_deadline` | Deadline math with `checked_mul`/`checked_add`; `None` for a zero or over-limit period. |
| `hd_balance_in_range` | `0..=MAX_BALANCE` check. |
| `hd_percentages_valid` | Non-zero percentages summing to exactly 10,000 bps. |
| `hd_will_well_formed` | Beneficiary count, percentages, balances and period relationship in one check. |

Gap addressed: entrypoints such as `check_in` compute
`now + checkin_period_days * SECONDS_PER_DAY` with unchecked operators. This
is safe today because `MAX_PERIOD_DAYS` bounds the period, so existing code
was left unchanged. The helper gives tests and future code a checked form
that stays correct if that bound changes.

## Hardening steps

1. Keep entrypoint behavior unchanged; adopt `hd_*` in new code and tests.
2. Run `hd_will_well_formed` against wills fetched in integration tests.
3. Follow the checklist in `docs/security-hardening.md`.

## Vulnerability scanning

The repository's `justfile` provides `just audit`
(`cargo audit --file Cargo.lock --deny warnings`) and a clippy recipe that
runs with `-D warnings`. See also `audit.toml` and `docs/FUZZING.md`.

## Status

Nothing in this change was compiled or run. Only two unit tests exist
(`deadline_checked`, `balance_range`); `hd_percentages_valid` and
`hd_will_well_formed` have no tests yet.
