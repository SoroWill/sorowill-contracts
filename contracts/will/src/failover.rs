//! Contract failover for high availability (#945).
//!
//! A Soroban contract cannot itself "fail over" the way a server process
//! can — there is no secondary process to promote. What this module adds is
//! the piece that *is* meaningful on-chain: an admin-controlled pointer to a
//! designated failover (standby) contract address, plus a state-sync payload
//! — built on [`crate::serialization::WillSnapshot`] — that the admin can
//! hand to that standby contract (e.g. via its own import entry point, or an
//! off-chain relay) to keep it current.
//!
//! Only the contract's configured admin (see [`crate::access`]) may set or
//! clear the failover target, mirroring the access-control pattern already
//! used for the blacklist/whitelist (#879/#880).

use soroban_sdk::{contracttype, Address, Env};

use crate::access;
use crate::serialization::{serialize_will, WillSnapshot};
use crate::types::Will;

#[contracttype]
#[derive(Clone)]
enum FailoverKey {
    /// The address of the standby contract to fail over to, if any.
    Target,
    /// Unix timestamp of the most recent successful state sync.
    LastSyncedAt,
}

/// Designates `target` as the failover (standby) contract. Requires the
/// configured admin's authorization (#945).
///
/// # Panics
/// Panics with [`crate::WillError::NotAdmin`] if no admin is configured, or
/// if the caller fails `target_auth`/the stored admin's `require_auth`.
pub fn set_failover_target(env: &Env, target: &Address) {
    access::require_admin(env);
    env.storage().instance().set(&FailoverKey::Target, target);
}

/// Returns the currently configured failover target, if any.
pub fn failover_target(env: &Env) -> Option<Address> {
    env.storage().instance().get(&FailoverKey::Target)
}

/// Clears the configured failover target. Requires admin authorization.
pub fn clear_failover_target(env: &Env) {
    access::require_admin(env);
    env.storage().instance().remove(&FailoverKey::Target);
}

/// `true` once a failover target has been configured.
pub fn has_failover_target(env: &Env) -> bool {
    env.storage().instance().has(&FailoverKey::Target)
}

/// Builds a state-sync payload for `will` and records the sync timestamp.
///
/// Requires admin authorization and a configured failover target (returns
/// `None` if neither is true, rather than panicking — a caller probing
/// whether failover is active should get a clean negative, not a trap).
/// The returned [`WillSnapshot`] is the same versioned, checksummed export
/// used for off-chain backups (#947/#948); failover state sync is simply one
/// consumer of it.
pub fn sync_will_to_failover(env: &Env, will: &Will) -> Option<WillSnapshot> {
    if !has_failover_target(env) {
        return None;
    }
    access::require_admin(env);
    env.storage()
        .instance()
        .set(&FailoverKey::LastSyncedAt, &env.ledger().timestamp());
    Some(serialize_will(env, will))
}

/// Unix timestamp of the most recent successful [`sync_will_to_failover`]
/// call, if any sync has happened yet.
pub fn last_synced_at(env: &Env) -> Option<u64> {
    env.storage().instance().get(&FailoverKey::LastSyncedAt)
}
