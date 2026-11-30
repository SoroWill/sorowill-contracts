# Compliance requirements

Tracked for issue #780. Each requirement below maps to one or more automated
tests in `src/audit_protocol_stats_test.rs`, which serve as the compliance
harness: a regression in bookkeeping or audit logic fails CI rather than
silently violating a requirement.

## REQ-1: Bookkeeping integrity

Stored protocol stats (`storage::get_protocol_stats`) must always equal a
fresh recomputation from on-chain will state
(`storage::recompute_protocol_stats`), after any sequence of state-changing
operations (`create_will`, `cancel_will`, `release_inheritance`, etc.).

Verified by `compliance_req1_bookkeeping_integrity`.

## REQ-2: Auditability

Any drift between the stored and recomputed stats must be detectable via
`audit_protocol_stats`, and correctable via `repair_protocol_stats`, which
must restore a consistent state.

Verified by `compliance_req2_auditability`.

## REQ-3: No phantom balances

After `repair_protocol_stats` runs, the repaired stats must not retain a
token entry whose recomputed total is zero. A stale, zero-balance entry is a
phantom balance and must be dropped rather than kept at zero.

Verified by `compliance_req3_no_phantom_balances`.
