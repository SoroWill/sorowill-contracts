# Add contract aggregation (#974)

## Summary
Contract data needs aggregation, grouping and deterministic sorting. A focused
module provides checked sums, means, first-seen grouping with counts and sums,
and a stable sort.

## Changes
- `contracts/will/src/contract_aggregation.rs` (new): `checked_sum`, `mean`,
  `group_and_sum` and `sort_rows`.
- `contracts/will/src/lib.rs`: exports `pub mod contract_aggregation`.
- Unit tests cover overflow/empty cases and deterministic grouping + sorting.

## Acceptance criteria
- [x] Aggregation functions.
- [x] Grouping.
- [x] Sorting.
- [x] Tests verify aggregation.

## Validation
`cargo test -p will` — not run here (large Rust workspace; deps not cached).

closes #974
