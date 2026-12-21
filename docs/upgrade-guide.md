# Contract Upgrade Guide

How releases of the `will` contract reach users and how existing wills are
carried across. See also [`EVENTS.md`](./EVENTS.md) (migration event and version
scheme), CONTRIBUTING.md ("Contract versioning", "Storage schema versioning") and
`spec/README.md`.

> Commands in this guide were not executed when it was written. Statements marked **(general guidance)** are standard Soroban/Stellar practice, not behaviour confirmed in this repository.

## What "upgrade" means here

Confirmed in the source:

- The contract has **no entry point that swaps its own Wasm in place** (no
  `update_current_contract_wasm` call in `contracts/will/src`). The files
  `issue_848_upgradeable_proxy_test.rs`, `issue_861_upgrade_timelock_test.rs` and
  `issue_862_contract_rollback_test.rs` are test fixtures, not contract features.
- `CONTRACT_VERSION` (`get_contract_version`, currently `1_004_000`, encoded
  major*1,000,000 + minor*1,000 + patch) is compiled into the binary and
  immutable after deployment.
- Persisted wills carry `schema_version` (`CURRENT_SCHEMA_VERSION` = 1).
  `migrate_will(will_id, owner)` is owner-authorized and opt-in; it returns early
  (no event) if the will is current, else runs `migration::upgrade`, saves, and
  emits `migrated`.

So an upgrade is either (a) a new deployment of a new binary, with funds and wills
moved by their owners, or (b) an operator-managed in-place Wasm update done
outside this repo's code. Option (b) requires an upgrade path the contract does
not provide today; do not assume it exists.

## Upgrade procedure

1. Change code; bump `CONTRACT_VERSION` and the crate `version` together, add a
   CHANGELOG entry, regenerate the spec (`scripts/export-spec.sh`), tag `vX.Y.Z`.
   `.github/scripts/check-contract-version.sh` checks version/tag agreement.
2. If the `Will` layout changes, follow the numbered steps in CONTRIBUTING.md
   (legacy type, decode arm in `decode_will`, migration step in `upgrade`, bump
   `CURRENT_SCHEMA_VERSION`, tests).
3. Build and gate: `just ci`.
4. Deploy to testnet with `DEPLOY_IDENTITY=<id> scripts/deploy-testnet.sh`; it
   fails if the deployed `get_contract_version` differs from the source constant
   before writing `deployments/testnet.json`.
5. Announce the new contract ID; owners call `migrate_will` on each will if the
   schema changed.

## Version compatibility

- Entry points must accept wills that have not yet been migrated (CONTRIBUTING.md).
- Downgrades are rejected: `migration::upgrade` returns `UnsupportedSchemaVersion`
  for a target above current, a will newer than the target, or a missing step.
- Integrators: read `get_contract_version` to detect behaviour changes and compare
  the exported spec JSON under `spec/` for signature changes.
- A release that keeps the layout keeps `CURRENT_SCHEMA_VERSION` and emits no
  `migrated` events.

## Testing steps

```sh
just ci
cargo test -p will migrate_will   # filter by name; see migrate_will_test.rs
scripts/export-spec.sh --check
```

Add a test that writes the old layout under `DataKey::Will(id)`, loads via
`get_will`, calls `migrate_will` and asserts the new version and field.
Then on testnet: create a will on the old contract, deploy the new one, call
`health_check` (expect `Healthy`), `verify_will_state`, and watch for `migrated`.

## Rollback procedure

- The schema cannot be migrated down. A rollback is therefore: stop pointing
  clients at the new contract ID and keep using the previous deployment, whose
  wills are untouched unless an owner already migrated them on the new one.
- Do not recommend `migrate_will` on mainnet wills until the new binary has passed
  the testing steps. Because migration is per will and owner-initiated, a staged
  rollout limits blast radius.
- Keep the previous Wasm hash and tag. If an operator-managed in-place update is
  used (outside this repo), redeploying the previous Wasm is the standard
  Soroban approach **(general guidance)**; confirm state compatibility first,
  since a migrated will may not decode under older code.
- After a rollback, run `audit_protocol_stats` and, on `Degraded`,
  `repair_protocol_stats`.
