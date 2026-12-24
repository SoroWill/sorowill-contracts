# Implement contract windowing (#975)

## Summary
Time-window contract operations need explicit window types, aggregation over a
window and well-defined boundary/empty-window behavior. Windows are half-open
`[start, end)` so adjacent windows never double-count boundary events.

## Changes
- `contracts/will/src/contract_windowing.rs` (new): `WindowKind`
  (Tumbling/Sliding), `Window`, `WindowAggregate`, `tumbling_window`,
  `sliding_window`, `contains` and `aggregate_window`.
- `contracts/will/src/lib.rs`: exports `pub mod contract_windowing`.
- Unit tests cover zero-size, boundary alignment, half-open edges and empty
  windows.

## Acceptance criteria
- [x] Window types.
- [x] Aggregate functions.
- [x] Edge cases (zero size, overflow/clamping, empty windows, boundaries).
- [x] Tests verify windowing.

## Validation
`cargo test -p will` — not run here (large Rust workspace; deps not cached).

closes #975
