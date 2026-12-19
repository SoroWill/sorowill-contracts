//! Admin-controlled address blacklist (#880) and whitelist (#879).
use crate::WillError;
use soroban_sdk::{contracttype, panic_with_error, Address, Env};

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
