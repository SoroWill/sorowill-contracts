//! Contract serialization and deserialization (#947, #948).
//!
//! Soroban's own `#[contracttype]` derive already gives [`crate::types::Will`]
//! a lossless on-chain/host round-trip via `to_xdr`/`from_xdr` (XDR is the
//! wire format the host itself uses), so this module does not reinvent that
//! encoding. What XDR alone does not provide is a **portable export
//! envelope**: a self-describing, versioned wrapper suitable for handing a
//! will's state to something outside the contract's own storage — an
//! off-chain indexer, a backup target, or (see [`crate::failover`]) a
//! secondary deployment being kept in sync — plus an integrity check so a
//! corrupted or truncated blob is rejected instead of silently
//! misinterpreted.
//!
//! [`WillSnapshot`] is that envelope: a `format_version` tag, the will's own
//! `schema_version` (so a consumer can tell the two apart — the envelope
//! format and the `Will` shape it carries evolve independently), the raw XDR
//! payload, and a SHA-256 checksum of that payload.

use soroban_sdk::{
    xdr::{FromXdr, ToXdr},
    Bytes, BytesN, Env,
};

use crate::types::Will;
use crate::WillError;

/// Version of the [`WillSnapshot`] envelope itself, independent of
/// [`crate::CURRENT_SCHEMA_VERSION`] (which versions `Will`'s own shape).
pub const SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// A versioned, integrity-checked export of a [`Will`].
#[soroban_sdk::contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WillSnapshot {
    /// Version of this envelope format; see [`SNAPSHOT_FORMAT_VERSION`].
    pub format_version: u32,
    /// The wrapped will's own `schema_version` at the time of export.
    pub schema_version: u32,
    /// XDR encoding of the wrapped `Will` (produced by `to_xdr`).
    pub payload: Bytes,
    /// `sha256(payload)`, checked by [`deserialize_will`] before decoding.
    pub checksum: BytesN<32>,
}

/// Serializes `will` into a portable, checksummed [`WillSnapshot`] (#947).
///
/// The payload is `will`'s XDR encoding; `checksum` is its SHA-256 digest, so
/// any bit flip or truncation in transit/storage is caught by
/// [`deserialize_will`] before the payload is ever decoded back into a
/// `Will`.
pub fn serialize_will(env: &Env, will: &Will) -> WillSnapshot {
    let payload = will.clone().to_xdr(env);
    let checksum: BytesN<32> = env.crypto().sha256(&payload).into();
    WillSnapshot {
        format_version: SNAPSHOT_FORMAT_VERSION,
        schema_version: will.schema_version,
        payload,
        checksum,
    }
}

/// Deserializes `snapshot` back into a [`Will`] (#948).
///
/// # Errors
/// - [`WillError::UnsupportedSchemaVersion`] if `snapshot.format_version` is
///   not [`SNAPSHOT_FORMAT_VERSION`].
/// - [`WillError::MigrationInvariantViolation`] if the recomputed SHA-256 of
///   `snapshot.payload` does not match `snapshot.checksum` — the payload has
///   been corrupted, truncated, or tampered with.
pub fn deserialize_will(env: &Env, snapshot: &WillSnapshot) -> Result<Will, WillError> {
    if snapshot.format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(WillError::UnsupportedSchemaVersion);
    }

    let actual: BytesN<32> = env.crypto().sha256(&snapshot.payload).into();
    if actual != snapshot.checksum {
        return Err(WillError::MigrationInvariantViolation);
    }

    Will::from_xdr(env, &snapshot.payload).map_err(|_| WillError::UnsupportedSchemaVersion)
}
