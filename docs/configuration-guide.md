# Contract Configuration Guide

How the `will` contract is configured. Every statement below was checked against
`contracts/will/src/` at the time of writing; items marked **(general guidance)**
are Soroban/Stellar practice, not repo facts.

## Key fact: there is no runtime contract-wide configuration

The `will` contract has no `initialize` entrypoint and no setter for global
parameters. Limits and TTL values are Rust constants compiled into the Wasm;
changing one requires a code change, a new build and a redeploy (see
[migration-checklist.md](./migration-checklist.md)). Behaviour that *is*
configurable at runtime is configured **per will**, by its owner, through the
arguments of `create_will` and the update entrypoints.

## 1. Configuration options

### Per-will options (runtime)

`create_will(owner, tokens, beneficiaries, checkin_period_days,
grace_period_days, guardians, guardian_threshold, keeper_bounty_bps,
confirmation_delay_seconds) -> u64` sets the initial values. Afterwards the owner can change them with:

| Entrypoint | What it changes |
|------------|-----------------|
| `update_periods` | check-in / grace periods |
| `update_beneficiaries` | beneficiary list |
| `update_guardians`, `update_guardians_weighted` | guardians (and weights) |
| `set_guardian_cooldown` | guardian cooldown in days (default constant is 7; it cannot be decreased, `GuardianCooldownCannotDecrease` = 61) |
| `set_guardian_vote_expiry` / `get_guardian_vote_expiry` | guardian vote expiry in days (`Option<u64>`) |
| `set_delegate` | optional delegate address for check-ins |
| `update_will_settings` | beneficiaries, guardians and periods (each optional) in one call |
| `top_up` | add tokens to an existing will |

### Compile-time limits (cannot be changed at runtime)

| Constant | Value | Where |
|----------|-------|-------|
| `MAX_BENEFICIARIES` | 10 | `lib.rs` |
| `MAX_GUARDIANS` | 3 | `lib.rs` |
| `MAX_TOKENS` | 10 | `lib.rs` |
| `MAX_PERIOD_DAYS` | 3,650 (check-in and grace periods must be 1..=3,650 days) | `lib.rs` |
| `MAX_BALANCE` | 10^30 base units per token | `lib.rs` |
| `MAX_KEEPER_BOUNTY_BPS` | 100 (1%) | `lib.rs` |
| `GUARDIAN_THRESHOLD` | 2 | `lib.rs` |
| `GUARDIAN_COOLDOWN_DAYS` | 7 | `lib.rs` |
| `BATCH_MAX` | 10 | `lib.rs` |
| `MAX_GET_WILLS_IDS` | 50 | `lib.rs` |
| `MAX_PAGE_SIZE` / `MAX_HISTORY_ENTRIES` | 50 / 50 | `storage.rs` |
| `LIFETIME_THRESHOLD` / `BUMP_AMOUNT` | 30 / 60 days of ledgers (`DAY_IN_LEDGERS` = 17,280, assuming 5 s ledgers) | `storage.rs` |
| `CONTRACT_VERSION` | 1_004_000 | `lib.rs` |
| `CURRENT_SCHEMA_VERSION` | 1 | `migration.rs` |

`MAX_WILLS_PER_INDEX` in `storage.rs` is defined twice (1,000 and 10), i.e. a
different value in a test/alternate build; check the `cfg` attributes before relying on it.

### Build-time configuration

- Cargo features in `contracts/will/Cargo.toml`: `testutils` (enables
  `soroban-sdk/testutils`) and a fuzz-harness feature that must never be used for a Wasm build (see [FUZZING.md](./FUZZING.md)).
- Release profile in the root `Cargo.toml` is tuned for Wasm size
  (`opt-level = "z"`, `lto`, `panic = "abort"`, `overflow-checks = true`); a
  `release-with-logs` profile inherits it with `debug-assertions`. See [WASM_SIZE.md](./WASM_SIZE.md).
- Deploy script environment variables: `DEPLOY_IDENTITY` (required),
  `NETWORK` (default `testnet`), `RPC_URL` (default `https://soroban-testnet.stellar.org`). See [deployment-guide.md](./deployment-guide.md).

### Access control (allow/deny lists)

`access.rs` implements an admin, a blacklist and an optional whitelist, and
`create_will` calls `access::enforce` for the owner and each beneficiary
(errors 69-72: `AdminAlreadySet`, `NotAdmin`, `AddressBlacklisted`,
`AddressNotWhitelisted`). At the commit reviewed, `lib.rs` exposes no public
entrypoint that calls `init_admin` or the setters, so this is not
configurable on a deployed contract through the contract's public interface.
Verify against the current `main` before depending on it.

The separate `contracts/beneficiary-whitelist` contract has a constructor
`__constructor(admin)` and entrypoints `add`, `remove`, `contains`.

## 2. Recommended settings

The repo does not prescribe values beyond its limits. Reasonable choices, derived from the code:

- Keep `keeper_bounty_bps` at or below 100; higher values fail with `KeeperBountyExceedsMax` (19).
- Use `guardian_threshold` within the guardian set; invalid thresholds fail with `InvalidGuardianThreshold` (20).
- Stay at or below 10 beneficiaries and 10 tokens; split across wills otherwise (README FAQ referenced in `lib.rs`).
- Beneficiary percentages must sum correctly (`InvalidPercentages` = 7).
- Check in well within the check-in period; the periods are in days, so leave margin for ledger-time drift.
- See [BEST_PRACTICES.md](./BEST_PRACTICES.md) for further owner-side advice.

## 3. Performance tuning

- Entry-point ledger footprints are tracked in [RESOURCE_COSTS.md](./RESOURCE_COSTS.md); `scripts/check_resource_costs.sh` regenerates the profile and fails if the committed table is stale.
- Wasm size: [WASM_SIZE.md](./WASM_SIZE.md). Broader tuning: [contract-performance-tuning.md](./contract-performance-tuning.md) and [CONTRACT_PROFILING.md](./CONTRACT_PROFILING.md).
- Use bounded reads: `get_wills` (max 50 ids), paged getters (`MAX_PAGE_SIZE` 50) and `batch_check_in` / `batch_create_wills` (max 10) instead of many single calls.
- Distribution limits are discussed in [DISTRIBUTE_RESOURCES.md](./DISTRIBUTE_RESOURCES.md).
- **(general guidance)** Simulate before submitting to get accurate resource fees; fewer tokens and beneficiaries per will means fewer ledger entries touched at release.

## 4. Security hardening

- Owner side: every mutating call uses `require_auth`; use a key you protect, and consider guardians (max 3) so a lost key does not strand funds.
- Contract side: the `release-with-logs` profile is for diagnostics only; deploy the plain `release` build.
- TTL: entries are bumped on access (threshold 30 days, extended to 60). **(general guidance)** Entries not touched for longer than their TTL can expire, so keep wills active or monitor TTL.
- Run the checks in [SECURITY_AUDIT_CHECKLIST.md](./SECURITY_AUDIT_CHECKLIST.md), [security-hardening.md](./security-hardening.md) and [TOKEN_PERMISSIONS.md](./TOKEN_PERMISSIONS.md).
- Report vulnerabilities privately per `SECURITY.md`.

*Commands and entrypoint names above were read from source; nothing was executed to produce this guide.*
