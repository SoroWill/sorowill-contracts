//! Client/contract version compatibility matrix (#873).
//!
//! `will_version_info::is_compatible` (#916) answers a yes/no question with
//! one rule: same major version, and the client is not newer than the
//! contract. This module makes the supported ranges explicit and enforceable:
//!
//! - [`MATRIX`] lists client version ranges and their support level:
//!   [`CompatLevel::Full`] or [`CompatLevel::Deprecated`] (still served, but
//!   the client should upgrade);
//! - [`check_client`] returns the level, or [`WillError::IncompatibleVersion`]
//!   for a version outside every range;
//! - [`check_schema`] does the same for a stored will's `schema_version`
//!   against the migration bounds.
//!
//! Versions use the contract's `major * 1_000_000 + minor * 1_000 + patch`
//! encoding.

use soroban_sdk::{contracttype, Env, Vec};

use crate::errors::WillError;
use crate::migration::{CURRENT_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION};
use crate::CONTRACT_VERSION;

#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CompatLevel {
    /// Fully supported.
    Full,
    /// Served, but scheduled for removal; clients should upgrade.
    Deprecated,
}

/// One row of the matrix: clients in `client_min..=client_max`.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CompatEntry {
    pub client_min: u32,
    pub client_max: u32,
    pub level: CompatLevel,
}

/// Supported client ranges, oldest first. 1.0.x-1.2.x clients predate the
/// current entrypoint set and are deprecated; 1.3.0 up to this contract's
/// own version are fully supported. A client newer than the contract is
/// never compatible, because it may call entrypoints that do not exist yet.
pub const MATRIX: [CompatEntry; 2] = [
    CompatEntry {
        client_min: 1_000_000,
        client_max: 1_002_999,
        level: CompatLevel::Deprecated,
    },
    CompatEntry {
        client_min: 1_003_000,
        client_max: CONTRACT_VERSION,
        level: CompatLevel::Full,
    },
];

/// Encodes `major.minor.patch`.
pub const fn encode(major: u32, minor: u32, patch: u32) -> u32 {
    major * 1_000_000 + minor * 1_000 + patch
}

/// Support level for a client built against `client_version`.
///
/// # Errors
/// [`WillError::IncompatibleVersion`] if no matrix row covers it.
pub fn check_client(client_version: u32) -> Result<CompatLevel, WillError> {
    MATRIX
        .iter()
        .find(|e| e.client_min <= client_version && client_version <= e.client_max)
        .map(|e| e.level)
        .ok_or(WillError::IncompatibleVersion)
}

/// Whether a will stored with `schema_version` can be read (and migrated).
///
/// # Errors
/// [`WillError::IncompatibleVersion`] outside the migration bounds.
pub fn check_schema(schema_version: u32) -> Result<(), WillError> {
    if (MIN_SUPPORTED_SCHEMA_VERSION..=CURRENT_SCHEMA_VERSION).contains(&schema_version) {
        Ok(())
    } else {
        Err(WillError::IncompatibleVersion)
    }
}

/// The matrix as a contract value, for a view entrypoint or an SDK.
pub fn matrix(env: &Env) -> Vec<CompatEntry> {
    let mut out = Vec::new(env);
    for entry in MATRIX.iter() {
        out.push_back(*entry);
    }
    out
}
