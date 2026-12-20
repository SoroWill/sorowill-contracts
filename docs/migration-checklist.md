# Contract Migration Checklist

Facts here come from `contracts/will/src/{lib,migration,storage}.rs`, `CONTRIBUTING.md` and `scripts/`. Commands were **not executed**. (PR #987 adds a separate `docs/upgrade-guide.md` that was not reviewed for this checklist.)

## What "migration" means in this repo

- **There is no in-place Wasm upgrade entrypoint** in `will` (no `upgrade`/`update_current_contract_wasm` caller was found in `lib.rs`). A new contract version is a **new deployment with a new contract ID**.
- Two version numbers exist: `CONTRACT_VERSION` (`lib.rs`, currently `1_004_000`, returned by `get_contract_version`) and `CURRENT_SCHEMA_VERSION` (`migration.rs`, currently `1`), stamped into each `Will.schema_version`.
- `migrate_will(will_id, owner)` is a per-will, owner-authorized call. It returns immediately when the will's `schema_version >= CURRENT_SCHEMA_VERSION`; otherwise it runs `migration::upgrade`, saves the will, appends an action-log entry and emits `will_migrated(old, new)`. Errors: `WillNotFound` (1), `NotOwner` (2); `UnsupportedSchemaVersion` (51) and `MigrationInvariantViolation` (54) come from the migration layer.
- Today the only step is v0 -> v1 (version number only). The `migrate_will` doc comment states that new wills are already written at the current version, so the call is effectively a no-op until a future schema bump.
- Reads go through `decode_will`, which accepts the current layout and known legacy layouts. Downgrades are unsupported.

## 1. Migration steps

1. Decide whether this is a **schema bump** (persisted `Will` layout changes) or a **code-only change**. For a schema bump follow CONTRIBUTING.md "Storage schema versioning": bump `CURRENT_SCHEMA_VERSION`, add a legacy decode arm in `decode_will` and a step in `upgrade`.
2. Bump `CONTRACT_VERSION` and the crate version together; run `./.github/scripts/check-contract-version.sh`.
3. Re-export the spec: `scripts/export-spec.sh` (new `spec/will-v<version>.json`) and `scripts/export-spec.sh --check`.
4. Build and deploy the new binary ([deployment-guide.md](./deployment-guide.md)); record the new contract ID (`deployments/testnet.json` for testnet).
5. Tell wallet/SDK users the new contract ID. Each owner calls `migrate_will` for the wills they want on the new schema. **State transfer between two contract instances is not provided by the contract**: wills on the old contract remain there. Plan how owners will recreate wills on the new contract (e.g. `cancel_will` then `create_will`); confirm exact semantics in source before publishing instructions.
6. Keep the old contract running until its wills are resolved or moved.

## 2. Verification checks

- `get_contract_version` equals the new `CONTRACT_VERSION` (the deploy script checks this on testnet).
- `health_check` is `Healthy`; `audit_protocol_stats` is consistent.
- For sampled wills: `get_will(id).schema_version == CURRENT_SCHEMA_VERSION` after `migrate_will`; `verify_will_state(id)` reports no issues (it also flags unsupported schema versions).
- `will_migrated` events seen for each migrated will ([EVENTS.md](./EVENTS.md)); `get_emergency_actions` can show the `MigrateWill` action log entry.
- Balances: compare each will's per-token balances before and after.

## 3. Rollback plan

- Schema migration is one-way; there is no downgrade path in code. A rollback therefore means **continuing to use the previous contract ID**, which is unaffected by a new deployment.
- Keep the previous Wasm, contract ID and `deployments/` entry (git history) before switching clients.
- If a bad deploy is caught before owners move over, point clients back to the old ID and deploy a fixed build as a new instance.
- If stats drift is detected on a contract, `repair_protocol_stats` exists; review its source and auth first.

## 4. Testing procedure

- Existing tests: `contracts/will/src/migrate_will_test.rs`, `get_contract_version_test.rs`; run `just test` (or `cargo test --workspace`) and `just ci`.
- For a new schema version, add a test that writes a legacy-layout will, calls `migrate_will` and asserts the new fields/defaults and `schema_version`.
- Dry-run on testnet with `scripts/deploy-testnet.sh`, then exercise `create_will`, `check_in`, `migrate_will` and `health_check` against it.
- Check resource cost drift with `scripts/check_resource_costs.sh` ([RESOURCE_COSTS.md](./RESOURCE_COSTS.md)).
