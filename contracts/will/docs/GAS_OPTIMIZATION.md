# Gas optimization guide (#881)

**Analysis:** `estimate_release_cost(will_id)` returns a `GasEstimate`: the upper
bound on token transfers a release performs (beneficiaries x funded tokens),
the per-call cap (`MAX_RELEASE_PAYOUTS`) and whether the will fits within it.
Call it by simulation before `release_inheritance`.

**Benchmarking:** `cargo test -p will --test benchmarks -- --nocapture` prints
instructions, memory/disk reads and writes per entrypoint (see GAS_BENCHMARKS.md).

**Guidelines**
- Keep beneficiary and token counts low; payouts grow with their product.
- Use `batch_check_in` / `batch_create_wills` instead of many single calls.
- Page list queries with small `limit` values.
- Run `audit_protocol_stats` / `health_check` via simulation only; they scan all wills.
- Monitor load with `get_performance_dashboard` (counters, triggered backlog, alert).
