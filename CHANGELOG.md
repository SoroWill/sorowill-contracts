# Changelog

All notable changes to the Will contract are documented here.

## [1] - Contract versioning

- Added `VERSION` constant to the Will contract.
- Added `get_contract_version` read-only query entrypoint.
- Added `get_contract_version_symbol` for human-readable version display.
- Version is now explicit and queryable so multiple deployed versions can be distinguished.

## [#969] - Contract indexing

- Added `contract_indexing` module: secondary token and status indexes over stored wills.
- Index creation via `build_index` (full rebuild from storage) and incremental `index_will`.
- Query optimisation: `lookup_by_token`/`lookup_by_status` return bounded, cursor-paginated id pages from the index entry instead of scanning and deserialising every will record.
- Maintenance: `verify_index` reports drift (`IndexDrift`), reads of the token index self-heal stale entries, `unindex_will`/`reindex_status` keep entries current, and `build_index` is an idempotent repair.
- Acceptance tests in `issue_969_indexing_test` cover creation, lookups, drift detection/repair, and agreement with a full scan.

## [#970] - Contract search

- Added `contract_search` module: a multi-criterion `SearchQuery` (owner, beneficiary, token, status, minimum balance) scored and ranked per result.
- Result ranking: fixed relevance weights per satisfied criterion; results ordered by score descending then id ascending, so full matches rank above partial ones deterministically.
- Candidate narrowing: the search derives its candidate id set from the cheapest index its criteria imply, falling back to a full id scan when no index applies.
- Acceptance tests in `issue_970_search_test` cover ranking, each criterion, limit truncation with full totals, and index fallback.

## [#971] - Contract sorting

- Added `contract_sorting` module: `SortSpec` sequences sort an already-loaded `Vec<Will>` by any of eight fields, first-difference-wins like a SQL `ORDER BY`.
- Reverse sorting: every criterion carries its own `descending` flag, so one call mixes directions without a second sort or an order-inverting page reversal.
- Performance: the comparator reads struct fields only (no deserialising storage reads) and the stable insertion sort is bounded by the page size (`storage::MAX_PAGE_SIZE`), preserving input order on ties.
- Acceptance tests in `issue_971_sorting_test` cover tie-breaks, per-field reversal, every field, and a full-page stable sort.

## [#972] - Contract filtering

- Added `contract_filtering` module: `WillFilter` combines owner, beneficiary, token and status dimensions with a list of numeric predicates.
- Filter operators: six comparisons (`Equal` through `LessThanOrEqual`) over eight filterable will fields, giving ranges and thresholds first-class support.
- Complex filters: dimensional criteria conjoin; the numeric list combines as either AND or OR via `match_all_numeric`.
- Performance: one predicate pass per candidate will with short-circuiting conjuncts and lazy, skip-on-missing id loading in `filter_ids`.
- Acceptance tests in `issue_972_filtering_test` cover every operator, both combinators, a full-page filter, and storage-backed id filtering.

## [#953-#956, #849] - Error-code completeness

- Added the `WillError` variants `NoDurableSnapshot` (77), `IntegrityCheckFailed` (78), `AtomicOperationFailed` (79) and `SupplyCapExceeded` (80), which the already-wired consistency, integrity, atomicity and durability modules referenced without a definition, together with their `ErrorCategory` classifications.

