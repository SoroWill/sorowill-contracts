//! Role-based access control for the will contract (issue #922).
//!
//! The will owner is always implicitly authorised. The owner may additionally
//! grant one [`VrRole`] per address per will. Roles are enforced by
//! [`require_role`], which is applied to the entrypoints added in
//! `will_audit`, `will_rollback` and `will_expiry`. Pre-existing entrypoints
//! are deliberately NOT rewired to this system.
//!
//! Error codes live in the 900-999 range ([`VrError`]); storage keys live in
//! the dedicated [`VrKey`] enum so they cannot collide with `DataKey`.

use soroban_sdk::{
    contracterror, contractimpl, contracttype, panic_with_error, symbol_short, Address, Env,
};

use crate::{storage, Will, WillContract, WillContractArgs, WillContractClient};

/// Errors for the access / audit / rollback / expiry modules (codes 900-999).
#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VrError {
    /// Caller does not hold a role permitted for this operation.
    AccessDenied = 901,
    /// Grantee already holds a role on this will.
    RoleAlreadyGranted = 902,
    /// Address holds no role on this will.
    RoleNotFound = 903,
    /// The will status does not permit this operation.
    NotEditable = 904,
    /// No snapshot is available to roll back to.
    NothingToRollback = 905,
    /// A snapshot failed its consistency check.
    InconsistentSnapshot = 906,
    /// Expiry timestamp is in the past or too far in the future.
    InvalidExpiry = 907,
    /// Renewal must move the expiry strictly forward.
    RenewalNotLater = 908,
    /// No expiry is configured for this will.
    NoExpiry = 909,
}

/// Roles that can be granted on a will. The owner is implicit.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VrRole {
    /// May run expiry checks.
    Executor,
    /// May read the audit log and run expiry checks.
    Auditor,
    /// May run expiry checks.
    Guardian,
}

/// Storage keys for the access, audit, rollback and expiry modules.
#[contracttype]
#[derive(Clone)]
pub enum VrKey {
    Role(u64, Address),
    AuditSeq(u64),
    Audit(u64, u32),
    Snaps(u64),
    Expiry(u64),
    ExpiryAlerted(u64),
}

/// Loads a will, panicking with the existing `WillError` when missing.
pub(crate) fn load(env: &Env, will_id: u64) -> Will {
    match storage::load_will(env, will_id) {
        Ok(will) => will,
        Err(e) => panic_with_error!(env, e),
    }
}

/// Returns the role held by `who` on `will_id`, if any.
pub(crate) fn role_of(env: &Env, will_id: u64, who: &Address) -> Option<VrRole> {
    env.storage()
        .persistent()
        .get(&VrKey::Role(will_id, who.clone()))
}

/// Authenticates `caller` and checks it is the owner or holds one of
/// `allowed`. Panics with [`VrError::AccessDenied`] otherwise.
pub(crate) fn require_role(env: &Env, will: &Will, caller: &Address, allowed: &[VrRole]) {
    caller.require_auth();
    if *caller == will.owner {
        return;
    }
    if let Some(role) = role_of(env, will.id, caller) {
        if allowed.contains(&role) {
            return;
        }
    }
    panic_with_error!(env, VrError::AccessDenied);
}

#[contractimpl]
impl WillContract {
    /// Grants `role` to `grantee` on `will_id`. Owner only.
    #[allow(deprecated)]
    pub fn vr_grant_role(env: Env, will_id: u64, grantee: Address, role: VrRole) {
        let will = load(&env, will_id);
        will.owner.require_auth();
        if role_of(&env, will_id, &grantee).is_some() {
            panic_with_error!(&env, VrError::RoleAlreadyGranted);
        }
        env.storage()
            .persistent()
            .set(&VrKey::Role(will_id, grantee.clone()), &role);
        env.events()
            .publish((symbol_short!("vr_grant"), will_id), (grantee, role));
        crate::will_audit::record(&env, will_id, &will.owner, symbol_short!("grant"));
    }

    /// Revokes the role held by `grantee`. Owner only.
    #[allow(deprecated)]
    pub fn vr_revoke_role(env: Env, will_id: u64, grantee: Address) {
        let will = load(&env, will_id);
        will.owner.require_auth();
        if role_of(&env, will_id, &grantee).is_none() {
            panic_with_error!(&env, VrError::RoleNotFound);
        }
        env.storage()
            .persistent()
            .remove(&VrKey::Role(will_id, grantee.clone()));
        env.events()
            .publish((symbol_short!("vr_revoke"), will_id), grantee);
        crate::will_audit::record(&env, will_id, &will.owner, symbol_short!("revoke"));
    }

    /// Returns the role held by `who` on `will_id`, if any.
    pub fn vr_get_role(env: Env, will_id: u64, who: Address) -> Option<VrRole> {
        role_of(&env, will_id, &who)
    }

    /// Returns `true` if `who` is the owner or holds any role on `will_id`.
    pub fn vr_is_authorized(env: Env, will_id: u64, who: Address) -> bool {
        let will = load(&env, will_id);
        who == will.owner || role_of(&env, will_id, &who).is_some()
    }
}
