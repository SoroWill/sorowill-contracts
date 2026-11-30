# Protocol stats audit mechanism

The contract maintains aggregate `ProtocolStats` (active will count and
locked balance per token) incrementally as wills are created, cancelled, and
released. Incremental bookkeeping can drift from the true on-chain state if a
future code path updates will balances without also updating the aggregate.

Two read-only/maintenance entry points guard against that drift, and are the
basis for the compliance checks in `COMPLIANCE.md`:

- **`audit_protocol_stats`** — recomputes `ProtocolStats` from scratch by
  walking every stored will, and returns both the stored and recomputed
  values along with whether they agree (`ProtocolStatsAudit::consistent`).
  Read-only; safe to call at any time.

- **`repair_protocol_stats`** — recomputes `ProtocolStats` the same way and
  overwrites the stored value with the recomputed one, dropping any token
  entry whose recomputed total is zero (a phantom balance). Returns the
  repaired stats.

Both are exercised end-to-end in `src/audit_protocol_stats_test.rs`, which
also deliberately corrupts the stored stats to verify that drift is both
detected and corrected.
