# Contract Troubleshooting Guide (error-code reference)

Complements [troubleshooting.md](./troubleshooting.md). **That file's error table
(codes 1-9) does not match `contracts/will/src/errors.rs`**; use the codes below, which were read from `WillError` in source. Commands were not executed.

## 1. Common errors

| Code | Name | Typical cause |
|------|------|---------------|
| 1 | `WillNotFound` | wrong will id / wrong contract instance |
| 2 | `NotOwner` | signer is not the will's owner |
| 3 | `WillNotActive` | operation needs an Active will |
| 4 | `WillNotTriggered` | release/claim before the will is triggered |
| 5 / 6 | `GracePeriodNotExpired` / `GracePeriodExpired` | timing of trigger or release vs grace period |
| 7 | `InvalidPercentages` | beneficiary percentages invalid |
| 8 / 9 | `AlreadyVoted` / `NotGuardian` | guardian vote problems |
| 10 | `CheckinNotDue` | check-in attempted when not due |
| 11 | `ZeroAmount` | amount of 0 |
| 12 | `TooManyBeneficiaries` | more than 10 |
| 16 | `MergeWouldExceedLimits` | merged will would exceed limits |
| 19 | `KeeperBountyExceedsMax` | keeper bounty above 100 bps |
| 20 | `InvalidGuardianThreshold` | threshold vs guardian set |
| 25 | `InvalidPeriod` | check-in/grace period 0 or above 3,650 days |
| 26 / 17 | `DuplicateGuardian` / `OwnerCannotBeGuardian` | guardian list |
| 28 / 40 / 42 | `InvalidToken` / `DuplicateToken` / `InvalidTokenCount` | token list |
| 29 / 63 | `DuplicateBeneficiary` / `OwnerCannotBeBeneficiary` | beneficiary list |
| 30 / 31 | `WillNotConfirmed` / `ConfirmationWindowExpired` | confirmation delay flow |
| 32 / 41 / 37 | `TooManyIds` / `BatchTooLarge` / `TooManyWills` | batch or index limits |
| 33 | `InsufficientBalance` | balance too low |
| 51 | `UnsupportedSchemaVersion` | unknown or downgrade schema version |
| 54 | `MigrationInvariantViolation` | migration produced an inconsistent will |
| 56 | `InvalidCursor` | bad pagination cursor |
| 59 | `BalanceExceedsMax` | above 10^30 base units |
| 60 / 36 | `AlreadyReleased` / `AlreadyClaimed` | duplicate release or claim |
| 65 | `TokenTransferFailed` | token contract rejected the transfer |
| 67 | `ReleaseInProgress` | reentrancy guard |
| 69-72 | `AdminAlreadySet`, `NotAdmin`, `AddressBlacklisted`, `AddressNotWhitelisted` | access control |

The full list (codes 1-72, not all shown here) is in `errors.rs`; the exported spec in `spec/will-v1.4.0.json` carries `WillError` as compiled. Match on the numeric code.

## 2. Solutions

- `NotOwner` / auth failures: sign with the owner key; the owner must authorize every mutating call.
- Limit errors (12, 19, 25, 32, 41, 59): reduce inputs to the limits in [configuration-guide.md](./configuration-guide.md).
- Timing errors (5, 6, 10): read `get_time_until_deadline` and `get_will_status`, then retry at the right time. Lifecycle rules: [STATUS_TRANSITIONS.md](./STATUS_TRANSITIONS.md).
- `TokenTransferFailed` / failed payouts: see `retry_failed_payout`; token-side permissions in [TOKEN_PERMISSIONS.md](./TOKEN_PERMISSIONS.md).
- `UnsupportedSchemaVersion`: the will predates supported layouts or the contract is older than the data; see [migration-checklist.md](./migration-checklist.md).
- Distribution too large / out of resources: [DISTRIBUTE_RESOURCES.md](./DISTRIBUTE_RESOURCES.md).
- **(general guidance)** Archived or expired ledger entries may need restoring through your Stellar tooling before they can be read.

## 3. Diagnostic steps

1. Confirm network, RPC URL and contract ID (`deployments/testnet.json` for testnet).
2. `get_contract_version` and `health_check` (look at `status` and `alert`).
3. `get_will`, `get_will_status`, `get_will_history` for the will in question; `verify_will_state(id)` lists consistency issues as symbols.
4. `audit_protocol_stats` if aggregate counts look wrong.
5. Inspect events ([EVENTS.md](./EVENTS.md)) and `get_emergency_actions`.
6. Reproduce with `just test` or a targeted `cargo test`; resource issues: `scripts/check_resource_costs.sh`.
7. **(general guidance)** Simulating a transaction first usually surfaces the contract error code before you pay fees.

## 4. Support contact

- Bugs and questions: open an issue at github.com/SoroWill/sorowill-contracts.
- Security vulnerabilities: do not open public issues; use GitHub Private Vulnerability Reporting (Security Advisories tab) or `security@sorowill.org` as listed in `SECURITY.md`.
