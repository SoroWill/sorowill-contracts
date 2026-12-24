//! Read-only version and compatibility views (issue #916).
//!
//! Versioning already exists: `CONTRACT_VERSION` (`major*1_000_000 +
//! minor*1_000 + patch`), per-will `schema_version`, `migration::upgrade` and
//! the owner-called `migrate_will`. This module adds only what was missing: a
//! single view that reports all of it together and a backwards-compatibility
//! check. It changes no stored data and no existing entrypoint.

use soroban_sdk::{contractimpl, contracttype, panic_with_error, Env};

use crate::migration::{CURRENT_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION};
use crate::{storage, WillContract, WillContractArgs, WillContractClient, CONTRACT_VERSION};

/// Snapshot of the contract's and one will's version state.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MkVersionInfo {
    /// Encoded contract version (`CONTRACT_VERSION`).
    pub contract_version: u32,
    /// Major component of `contract_version`.
    pub major: u32,
    /// Schema version new and migrated wills are written with.
    pub schema_current: u32,
    /// Oldest schema version the contract can still read.
    pub schema_min: u32,
    /// The queried will's stored schema version.
    pub will_schema: u32,
    /// True if `migrate_will` would change the will.
    pub needs_migration: bool,
}

/// Major component of an encoded version.
pub fn major_of(version: u32) -> u32 {
    version / 1_000_000
}

/// Backwards compatibility rule: a client built against `client_version` is
/// compatible when the major versions match and the client is not newer than
/// the contract.
pub fn is_compatible(client_version: u32) -> bool {
    major_of(client_version) == major_of(CONTRACT_VERSION) && client_version <= CONTRACT_VERSION
}

#[contractimpl]
impl WillContract {
    /// Version state of the contract and of `will_id`.
    pub fn mk_version_info(env: Env, will_id: u64) -> MkVersionInfo {
        let will = match storage::load_will(&env, will_id) {
            Ok(w) => w,
            Err(e) => panic_with_error!(&env, e),
        };
        MkVersionInfo {
            contract_version: CONTRACT_VERSION,
            major: major_of(CONTRACT_VERSION),
            schema_current: CURRENT_SCHEMA_VERSION,
            schema_min: MIN_SUPPORTED_SCHEMA_VERSION,
            will_schema: will.schema_version,
            needs_migration: will.schema_version < CURRENT_SCHEMA_VERSION,
        }
    }

    /// Whether a client built against `client_version` can talk to this contract.
    pub fn mk_is_compatible(_env: Env, client_version: u32) -> bool {
        is_compatible(client_version)
    }

    /// Whether a stored schema version can be read (and migrated) here.
    #[allow(clippy::absurd_extreme_comparisons)]
    pub fn mk_schema_supported(_env: Env, schema_version: u32) -> bool {
        (MIN_SUPPORTED_SCHEMA_VERSION..=CURRENT_SCHEMA_VERSION).contains(&schema_version)
    }
}
