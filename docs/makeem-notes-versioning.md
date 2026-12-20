# Note to maintainers: contract versioning (#916)

Versioning already existed before this change, so it was not re-implemented:

- `CONTRACT_VERSION` (`major*1_000_000 + minor*1_000 + patch`) via `get_contract_version`.
- Per-will `schema_version`, `migration::CURRENT_SCHEMA_VERSION`, `migration::upgrade`.
- Owner-called `migrate_will` (see `docs/EVENTS.md`).

Added in `contracts/will/src/will_version_info.rs` (read-only, no storage changes):

| Entrypoint | Purpose |
|---|---|
| `mk_version_info(will_id)` | contract version, major, current/min schema, the will's schema, `needs_migration` |
| `mk_is_compatible(client_version)` | same major version and client not newer than the contract |
| `mk_schema_supported(v)` | `MIN_SUPPORTED_SCHEMA_VERSION <= v <= CURRENT_SCHEMA_VERSION` |

When the `Will` layout changes: bump `CURRENT_SCHEMA_VERSION`, add a legacy decode arm and a
migration step in `migration.rs`, and bump `CONTRACT_VERSION` major only for breaking ABI changes
(the compatibility rule above keys off the major).
