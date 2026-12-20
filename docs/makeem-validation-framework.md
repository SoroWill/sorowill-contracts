# Will validation framework (#915)

`contracts/will/src/will_validation.rs` provides named rule checks over `create_will` inputs.

| Entrypoint | Behaviour |
|---|---|
| `mk_validate_will_params(...)` | read-only; returns every violated `MkRule` (empty = valid) |
| `mk_assert_valid_params(...)` | panics with `MkError::ValidationFailed` (957) on any violation |
| `mk_rule_message(rule)` | short Symbol message for a rule |

Rules and limits (crate constants): beneficiary count (`MAX_BENEFICIARIES`), duplicate beneficiaries,
percentage range 1..=10000, percentage sum == 10000 (all-percentage splits only), fixed amounts > 0,
token count (`MAX_TOKENS`), duplicate tokens, token amount 1..=`MAX_BALANCE`, check-in and grace period
1..=`MAX_PERIOD_DAYS`, guardian count (`MAX_GUARDIANS`), duplicate guardians, guardian threshold
(0 without guardians, else 1..=count), keeper bounty <= `MAX_KEEPER_BOUNTY_BPS`.

Limitations: advisory pre-flight only; `create_will` is not rewired to it and may differ in edge cases
(mixed percentage/fixed splits are not sum-checked; the threshold rule is an approximation).
To add a rule: add an `MkRule` variant, a `message` arm, a check in `check`, and a test.
