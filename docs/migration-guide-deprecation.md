# Deprecation and migration guide

This guide applies once the admin publishes a deprecation notice
(`deprecation::announce`, #874). It explains how to move to the
replacement contract.

## Phases

| Phase | What still works |
|---|---|
| `Deprecated` (notice published, before `sunset_at`) | Everything. Watch for the `deprecat` event and plan the move. |
| `Sunset` (at or after `sunset_at`) | Only calls that move existing funds out: release, cancel and withdraw. New wills and top-ups fail with `ContractSunset` (93). |

`sunset_at` is always at least 90 days (`MIN_NOTICE_SECONDS`) after the
first announcement. A later announcement can push the date out but never
brings it closer.

## Steps for will owners

1. Read the notice through `deprecation::notice` to get the sunset date, the
   replacement contract address and the guide link.
2. Check in on the old will as usual until you have moved.
3. Create the new will on the replacement contract with the same
   beneficiaries, guardians and periods.
4. Cancel the old will, which refunds its balance to the owner, then fund
   the new will.
5. Point your client SDK at the replacement address.

## Steps for integrators

- Read `deprecation::phase` on startup and warn your users while it is
  `Deprecated`.
- After the sunset, stop sending create and top-up transactions to the old
  contract. They fail with `ContractSunset`.
