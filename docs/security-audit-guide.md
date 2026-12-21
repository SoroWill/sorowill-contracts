# Contract Security Audit Guide

A process guide for auditors and reviewers of the `will` contract. It
complements [`SECURITY_AUDIT_CHECKLIST.md`](./SECURITY_AUDIT_CHECKLIST.md) (status
and pre-release items), [`SECURITY-REVIEW.md`](./SECURITY-REVIEW.md) (internal review),
[`security-hardening.md`](./security-hardening.md) and
[`CONTRACT_RISK_ASSESSMENT.md`](./CONTRACT_RISK_ASSESSMENT.md). It does not claim the
contract has been audited; no external report is published.

> Commands in this guide were not executed when it was written. Statements marked **(general guidance)** are standard Soroban/Stellar practice, not behaviour confirmed in this repository.

## Scope

In scope: `contracts/will` (entry points in `src/lib.rs`, state in `storage.rs`,
`types.rs`, `errors.rs`, `events.rs`, `migration.rs`, `guards.rs`, `health.rs`) and
`contracts/beneficiary-whitelist`. Out of scope unless agreed: token contracts the
will calls, the Stellar network, off-chain indexers. Record the commit hash and
`get_contract_version` value reviewed.

## Audit checklist

Use the machine-readable checklist in `audit.toml` (`[[audit.checklist]]`, ids
`AC-01`...; areas such as access-control), answering pass/fail/n/a with evidence,
plus the repo-specific threat areas below.

| Area | What to verify | Where |
|---|---|---|
| Authorization | Every state-changing entry point calls `require_auth` for the right party (owner, guardian, delegate, keeper) | `lib.rs`, `guards.rs`, `access.rs` |
| Release correctness | Release only after check-in deadline plus grace; no double release (`AlreadyReleased`, `ReleaseInProgress`); reentrancy guard | `release_inheritance`, `reentrancy_guard_test.rs` |
| Payout math | Percentages/fixed amounts, rounding, bounty cap (`MAX_KEEPER_BOUNTY_BPS` = 100), sum equals balance (`DistributionMismatch`) | `bounty_rounding.rs`, `distribute_overflow_safety_test.rs` |
| Failed transfers | A failing token transfer records a failed payout and does not block others; `retry_failed_payout` | `payfail` event, `NoFailedPayout` |
| Guardians | Threshold, weights (`MAX_GUARDIAN_WEIGHT`), vote freshness/purge, cancel flow | `guardian_*_test.rs`, ADR `0001-guardian-threshold.md` |
| Bounds | `MAX_BENEFICIARIES`, `MAX_TOKENS`, `MAX_PERIOD_DAYS`, `MAX_BALANCE`, per-index cap | `lib.rs`, `storage.rs` |
| Accounting | Protocol stats vs per-will balances (`audit_protocol_stats`, `health_check`) | `balance_consistency.rs`, `health.rs` |
| Storage/TTL | Entries cannot silently expire mid-life; migration keeps old wills decodable | `storage.rs`, `migration.rs` |
| Events/errors | Events published for each state change; errors match README table | `events.rs`, `errors.rs` |

## Code review guidelines

- Review against the diff and the invariants above; read each `#[contractimpl]`
  function's doc comment for its documented panics and compare with the body.
- Check arithmetic uses checked operations (`BalanceExceedsMax`, `DivisionByZero`).
- A change to a public signature or shared type needs the crate version bump and
  regenerated spec (`CONTRIBUTING.md`, `spec/README.md`).
- Behaviour changes need a `CONTRACT_VERSION` bump and CHANGELOG entry.
- Treat `audit.toml` `[advisories] ignore` entries as review items: each must carry
  a justification comment.

## Testing procedures

Commands from the repo's `justfile` and docs:

```sh
just test        # cargo test --workspace
just lint        # cargo clippy --all-targets -- -D warnings
just audit       # cargo audit --file Cargo.lock --deny warnings (needs cargo-audit)
just ci          # fmt-check, lint, test, build
cargo test --package will fuzz_test          # proptest suite (docs/FUZZING.md)
cargo +nightly fuzz run create_will          # libFuzzer, from fuzz/
```

Fuzz targets present: `create_will`, `guardian_quorum`, `update_beneficiaries`
(`fuzz/fuzz_targets`). `FUZZING.md` lists entry points without fuzz coverage; those
rely on unit tests only, so give them extra manual attention. CI dependency audit
runs from `.github/workflows/audit.yml`.

## Report template

The skeleton lives in `audit.toml` under `[audit.report]`. Suggested markdown form:

```md
# Contract Security Audit Report
- Scope: <crates, commit hash, CONTRACT_VERSION>
- Methodology: <manual review, fuzzing, dependency audit, tools + versions>
- Findings: id | severity | location | description | recommendation | status
- Summary: resolved N / open N / accepted N
- Sign-off: <auditor, date>
```

When a report exists, link it in `SECURITY_AUDIT_CHECKLIST.md`.

## Reporting vulnerabilities

Per `SECURITY.md`: do not use public issues or PRs. Use GitHub Private
Vulnerability Reporting (preferred) or `security@sorowill.org`. Stated targets:
acknowledgment within 48 hours, triage within 5 business days, fix before public advisory.
