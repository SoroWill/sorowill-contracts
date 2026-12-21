# Contract Deployment Guide

Based on `scripts/deploy-testnet.sh`, `justfile`, `CONTRIBUTING.md`
and `deployments/testnet.json`. The commands in this guide were **not executed** while writing it.

## 1. Prerequisites

From the header of `scripts/deploy-testnet.sh`:

- `stellar-cli` >= 22.0.0 (`cargo install --locked stellar-cli`). `scripts/export-spec.sh` additionally needs Stellar CLI >= 25.2.0 and `jq`.
- Rust target `wasm32v1-none` (`rustup target add wasm32v1-none`).
- A funded stellar-cli identity, e.g. `stellar keys generate deployer --network testnet --fund`, or import one with `stellar keys add deployer --secret-key`.
- Optional: `just` for the task runner (`just --list`).

Pre-flight (from the justfile; `just ci` runs `fmt-check`, `lint`, `test`, `build` in order):

```sh
just ci
./.github/scripts/check-contract-version.sh   # CONTRACT_VERSION must match contracts/will/Cargo.toml (and git tag, if present)
```

## 2. Deployment steps

### Testnet (scripted)

```sh
DEPLOY_IDENTITY=deployer ./scripts/deploy-testnet.sh
```

Optional env vars: `NETWORK` (default `testnet`), `RPC_URL` (default
`https://soroban-testnet.stellar.org`). The script:

1. runs `.github/scripts/check-contract-version.sh`;
2. builds `cargo build --package will --release --target wasm32v1-none`, expecting `target/wasm32v1-none/release/will.wasm`;
3. runs `stellar contract deploy --wasm ... --source $DEPLOY_IDENTITY --network ... --rpc-url ...`;
4. verifies the deployment (section 3);
5. writes `deployments/testnet.json` (`WillContract`, `network`, `deployedAt`).

Review and commit the updated `deployments/testnet.json`; see CONTRIBUTING.md, "Updating deployments/testnet.json after a redeploy". In this checkout the file's `WillContract` and `deployedAt` values are empty strings.

### Other networks

The repo provides no mainnet script. **(general guidance)** Follow the same
build and `stellar contract deploy` sequence with your network alias and RPC URL, and
review [SECURITY_AUDIT_CHECKLIST.md](./SECURITY_AUDIT_CHECKLIST.md) first.

### No initialization step

The `will` contract has no `initialize` entrypoint, so deployment is complete once the Wasm is deployed; wills are created afterwards with `create_will`. (The `beneficiary-whitelist` contract does take an `admin` constructor argument.) See [configuration-guide.md](./configuration-guide.md).

## 3. Verification

- The script calls `get_contract_version` on the new contract and compares it with `CONTRACT_VERSION` in `contracts/will/src/lib.rs`; on mismatch it exits non-zero **before** writing `deployments/testnet.json` (stale build or wrong `--wasm`).
- Manual re-check:
  ```sh
  stellar contract invoke --id <CONTRACT_ID> --source <identity> --network testnet -- get_contract_version
  stellar contract invoke --id <CONTRACT_ID> --source <identity> --network testnet -- health_check
  ```
  `health_check` returns `contract_version`, `status` (`Healthy` or `Degraded`), `active_will_count`, `stats_consistent` and `alert`. A fresh deployment is expected to report consistent stats (not confirmed by running it).
- Spec drift: `scripts/export-spec.sh --check` compares the built contract's spec with the committed `spec/will-v<version>.json` (see `spec/README.md`).
- Smoke test: `scripts/integration_test.sh` exists; read it before use, as its requirements were not reviewed here.

## 4. Monitoring setup

- Poll `health_check` and alert when `alert` is true (`Degraded`). Use `audit_protocol_stats` for detail and `verify_will_state(will_id)` for per-will consistency issues. `repair_protocol_stats` exists for fixing stats drift; review its source and authorization before use.
- Subscribe to contract events; the catalogue is in [EVENTS.md](./EVENTS.md) (atomicity notes in [EVENT_ATOMICITY.md](./EVENT_ATOMICITY.md)). `will_migrated` is emitted by `migrate_will`.
- Watch resource costs against [RESOURCE_COSTS.md](./RESOURCE_COSTS.md).
- **(general guidance)** Storage TTL: the contract bumps entries to 60 days when below 30 days on access; wills nobody touches can still expire, so watch TTLs of long-lived wills with your RPC provider's tooling.
- For a monitoring guide of its own, see PR #987 (open at the time of writing; not linked here).

## Rollback / redeploy

Deploying again creates a new contract ID; old wills stay on the old contract. See [migration-checklist.md](./migration-checklist.md).
