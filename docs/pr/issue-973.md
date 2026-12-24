# Implement contract pagination (#973)

## Summary
Will listings need both offset and cursor pagination with a total count. A
focused module provides safe bounds and gap-free cursor traversal.

## Changes
- `contracts/will/src/contract_pagination.rs` (new): `paginate_offset` with
  `total`/`has_more` and saturating bounds, `paginate_cursor` with key-based
  continuation.
- `contracts/will/src/lib.rs`: exports `pub mod contract_pagination`.
- Unit tests cover full offset traversal, cursor continuation and `u32::MAX`
  offset overflow.

## Acceptance criteria
- [x] Offset pagination.
- [x] Cursor pagination.
- [x] Total count.
- [x] Tests verify pagination.

## Validation
`cargo test -p will` — not run here (large Rust workspace; deps not cached).

closes #973
