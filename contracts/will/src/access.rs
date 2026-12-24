//! Admin-controlled address blacklist (#880) and whitelist (#879).
use crate::{WillContract, WillContractArgs, WillContractClient, WillError};
use soroban_sdk::{contractimpl, contracttype, panic_with_error, Address, Env};

#[contracttype]
#[derive(Clone)]
enum AccessKey {
    Admin,
    Blacklisted(Address),
    Whitelisted(Address),
    WhitelistEnabled,
}

pub fn admin(env: &Env) -> Option<Address> {
    env.storage().instance().get(&AccessKey::Admin)
}

/// Sets the admin once. Panics with `AdminAlreadySet` on a second call.
pub fn init_admin(env: &Env, admin: &Address) {
    admin.require_auth();
    if self::admin(env).is_some() {
        panic_with_error!(env, WillError::AdminAlreadySet);
    }
    env.storage().instance().set(&AccessKey::Admin, admin);
}

/// Requires the stored admin's authorization; panics `NotAdmin` if none is set.
pub fn require_admin(env: &Env) {
    match admin(env) {
        Some(a) => a.require_auth(),
        None => panic_with_error!(env, WillError::NotAdmin),
    }
}

pub fn set_blacklisted(env: &Env, who: &Address, blocked: bool) {
    let key = AccessKey::Blacklisted(who.clone());
    if blocked {
        env.storage().instance().set(&key, &true);
    } else {
        env.storage().instance().remove(&key);
    }
}

pub fn set_whitelisted(env: &Env, who: &Address, allowed: bool) {
    let key = AccessKey::Whitelisted(who.clone());
    if allowed {
        env.storage().instance().set(&key, &true);
    } else {
        env.storage().instance().remove(&key);
    }
}

pub fn set_whitelist_enabled(env: &Env, enabled: bool) {
    env.storage()
        .instance()
        .set(&AccessKey::WhitelistEnabled, &enabled);
}

pub fn is_blacklisted(env: &Env, who: &Address) -> bool {
    env.storage()
        .instance()
        .has(&AccessKey::Blacklisted(who.clone()))
}

pub fn is_whitelisted(env: &Env, who: &Address) -> bool {
    env.storage()
        .instance()
        .has(&AccessKey::Whitelisted(who.clone()))
}

pub fn whitelist_enabled(env: &Env) -> bool {
    env.storage()
        .instance()
        .get(&AccessKey::WhitelistEnabled)
        .unwrap_or(false)
}

/// Enforcement: blacklisted addresses are always refused; when the whitelist
/// is enabled, only whitelisted addresses are accepted.
pub fn enforce(env: &Env, who: &Address) {
    if is_blacklisted(env, who) {
        panic_with_error!(env, WillError::AddressBlacklisted);
    }
    if whitelist_enabled(env) && !is_whitelisted(env, who) {
        panic_with_error!(env, WillError::AddressNotWhitelisted);
    }
}

#[contractimpl]
impl WillContract {
    /// Sets the contract admin once. Panics with `AdminAlreadySet` on a
    /// second call (#880).
    pub fn set_admin(env: Env, admin: Address) {
        init_admin(&env, &admin);
    }

    /// Returns the configured admin, if any (#880).
    pub fn get_admin(env: Env) -> Option<Address> {
        self::admin(&env)
    }

    /// Admin-only: blocks or unblocks an address from using the contract
    /// (#880).
    pub fn set_blacklisted(env: Env, who: Address, blocked: bool) {
        require_admin(&env);
        self::set_blacklisted(&env, &who, blocked);
    }

    /// Admin-only: adds or removes an address from the whitelist (#879).
    pub fn set_whitelisted(env: Env, who: Address, allowed: bool) {
        require_admin(&env);
        self::set_whitelisted(&env, &who, allowed);
    }

    /// Admin-only: enables or disables whitelist enforcement (#879).
    pub fn set_whitelist_enabled(env: Env, enabled: bool) {
        require_admin(&env);
        self::set_whitelist_enabled(&env, enabled);
    }

    pub fn is_blacklisted(env: Env, who: Address) -> bool {
        self::is_blacklisted(&env, &who)
    }

    pub fn is_whitelisted(env: Env, who: Address) -> bool {
        self::is_whitelisted(&env, &who)
    }

    pub fn whitelist_enabled(env: Env) -> bool {
        self::whitelist_enabled(&env)
    }
}
