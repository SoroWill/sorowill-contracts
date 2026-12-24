//! Roles (#871), per-address rate limits (#878), time windows (#877) and the
//! signature replay guard (#870).
use crate::{WillContract, WillContractArgs, WillContractClient, WillError, WillStatus};
use soroban_sdk::{
    contractimpl, contracttype, panic_with_error, symbol_short, xdr::ToXdr, Address, Bytes, BytesN,
    Env,
};

/// Roles. `Admin` is set once by `init_roles`; `Operator` is granted by an admin.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Admin,
    Operator,
}

/// Fine-grained permissions mapped onto roles by [`role_allows`].
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    ManageRoles,
    ConfigureLimits,
    ConfigureWindow,
}

/// Permission mapping: Admin holds every permission; Operator may only
/// configure rate limits.
pub fn role_allows(role: Role, perm: Permission) -> bool {
    match role {
        Role::Admin => true,
        Role::Operator => perm == Permission::ConfigureLimits,
    }
}

/// Per-address rate limit: at most `max_ops` creations per `window_secs`.
/// `max_ops == 0` disables the limit.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RateLimit {
    pub max_ops: u32,
    pub window_secs: u64,
}

/// UTC hour-of-day window in which `create_will` is allowed:
/// `[start_hour, end_hour)`, wrapping past midnight when `start > end`.
/// `start_hour == end_hour` disables the restriction.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationWindow {
    pub start_hour: u32,
    pub end_hour: u32,
}

#[contracttype]
#[derive(Clone)]
enum GuardKey {
    Role(Address),
    RateLimit,
    RateState(Address),
    Window,
    SigningKey(u64),
    Nonce(u64),
}

// ── roles ───────────────────────────────────────────────────────────────────

pub fn role_of(env: &Env, who: &Address) -> Option<Role> {
    env.storage().instance().get(&GuardKey::Role(who.clone()))
}

pub fn has_permission(env: &Env, who: &Address, perm: Permission) -> bool {
    role_of(env, who).is_some_and(|r| role_allows(r, perm))
}

/// Authenticates `caller` and requires `perm`; panics `NotAuthorized`.
pub fn require_permission(env: &Env, caller: &Address, perm: Permission) {
    caller.require_auth();
    if !has_permission(env, caller, perm) {
        panic_with_error!(env, WillError::NotAuthorized);
    }
}

pub fn init_roles(env: &Env, admin: &Address) {
    admin.require_auth();
    if env.storage().instance().has(&GuardKey::Role(admin.clone())) || any_admin(env) {
        panic_with_error!(env, WillError::RolesAlreadyInitialized);
    }
    env.storage()
        .instance()
        .set(&GuardKey::Role(admin.clone()), &Role::Admin);
    env.storage().instance().set(
        &GuardKey::Window,
        &OperationWindow {
            start_hour: 0,
            end_hour: 0,
        },
    );
}

fn any_admin(env: &Env) -> bool {
    // The window key is written only by `init_roles`, so it marks initialization.
    env.storage().instance().has(&GuardKey::Window)
}

pub fn set_role(env: &Env, who: &Address, role: Option<Role>) {
    let key = GuardKey::Role(who.clone());
    match role {
        Some(r) => env.storage().instance().set(&key, &r),
        None => env.storage().instance().remove(&key),
    }
}

// ── rate limiting ───────────────────────────────────────────────────────────

pub fn rate_limit(env: &Env) -> RateLimit {
    env.storage()
        .instance()
        .get(&GuardKey::RateLimit)
        .unwrap_or(RateLimit {
            max_ops: 0,
            window_secs: 0,
        })
}

pub fn set_rate_limit(env: &Env, limit: RateLimit) {
    env.storage().instance().set(&GuardKey::RateLimit, &limit);
}

/// Counts one operation for `who`, panicking `RateLimitExceeded` over the cap.
pub fn enforce_rate_limit(env: &Env, who: &Address) {
    let limit = rate_limit(env);
    if limit.max_ops == 0 {
        return;
    }
    let now = env.ledger().timestamp();
    let key = GuardKey::RateState(who.clone());
    let (start, count): (u64, u32) = env.storage().temporary().get(&key).unwrap_or((now, 0));
    let (start, count) = if now.saturating_sub(start) >= limit.window_secs {
        (now, 0)
    } else {
        (start, count)
    };
    if count >= limit.max_ops {
        panic_with_error!(env, WillError::RateLimitExceeded);
    }
    env.storage().temporary().set(&key, &(start, count + 1));
    let ttl = (limit.window_secs / 5).min(u32::MAX as u64) as u32 + 1;
    env.storage().temporary().extend_ttl(&key, ttl, ttl);
}

// ── time window ─────────────────────────────────────────────────────────────

pub fn window(env: &Env) -> OperationWindow {
    env.storage()
        .instance()
        .get(&GuardKey::Window)
        .unwrap_or(OperationWindow {
            start_hour: 0,
            end_hour: 0,
        })
}

pub fn set_window(env: &Env, w: OperationWindow) {
    if w.start_hour > 23 || w.end_hour > 23 {
        panic_with_error!(env, WillError::InvalidPeriod);
    }
    env.storage().instance().set(&GuardKey::Window, &w);
}

pub fn in_window(w: OperationWindow, timestamp: u64) -> bool {
    if w.start_hour == w.end_hour {
        return true;
    }
    let h = ((timestamp / 3_600) % 24) as u32;
    if w.start_hour < w.end_hour {
        h >= w.start_hour && h < w.end_hour
    } else {
        h >= w.start_hour || h < w.end_hour
    }
}

pub fn enforce_window(env: &Env) {
    if !in_window(window(env), env.ledger().timestamp()) {
        panic_with_error!(env, WillError::OutsideOperationWindow);
    }
}

// ── signature replay guard ──────────────────────────────────────────────────

pub fn set_signing_key(env: &Env, will_id: u64, key: &BytesN<32>) {
    env.storage()
        .persistent()
        .set(&GuardKey::SigningKey(will_id), key);
}

pub fn next_nonce(env: &Env, will_id: u64) -> u64 {
    env.storage()
        .persistent()
        .get(&GuardKey::Nonce(will_id))
        .unwrap_or(0)
}

/// Message signed by the owner: `xdr(contract) || will_id_be || nonce_be`.
/// Binding the contract address stops cross-deployment replay.
pub fn signed_message(env: &Env, will_id: u64, nonce: u64) -> Bytes {
    let mut m = env.current_contract_address().to_xdr(env);
    m.extend_from_array(&will_id.to_be_bytes());
    m.extend_from_array(&nonce.to_be_bytes());
    m
}

/// Validates the signature and consumes `nonce`. Nonces are strictly
/// sequential, so any reused or out-of-order nonce fails `ReplayedNonce`.
pub fn verify_and_consume(env: &Env, will_id: u64, nonce: u64, sig: &BytesN<64>) {
    let key: BytesN<32> = match env
        .storage()
        .persistent()
        .get(&GuardKey::SigningKey(will_id))
    {
        Some(k) => k,
        None => panic_with_error!(env, WillError::SigningKeyNotSet),
    };
    if nonce != next_nonce(env, will_id) {
        panic_with_error!(env, WillError::ReplayedNonce);
    }
    env.crypto()
        .ed25519_verify(&key, &signed_message(env, will_id, nonce), sig);
    env.storage()
        .persistent()
        .set(&GuardKey::Nonce(will_id), &(nonce + 1));
}

#[contractimpl]
impl WillContract {
    /// Grants `admin` the `Admin` role once. Panics `RolesAlreadyInitialized`
    /// on a second call (#871).
    pub fn init_roles(env: Env, admin: Address) {
        init_roles(&env, &admin);
    }

    /// Returns the role granted to `who`, if any (#871).
    pub fn get_role(env: Env, who: Address) -> Option<Role> {
        role_of(&env, &who)
    }

    /// Admin-only: grants or revokes `who`'s role (#871).
    pub fn set_role(env: Env, caller: Address, who: Address, role: Option<Role>) {
        require_permission(&env, &caller, Permission::ManageRoles);
        set_role(&env, &who, role);
    }

    /// Returns whether `who` holds `perm` through their granted role (#871).
    pub fn has_permission(env: Env, who: Address, perm: Permission) -> bool {
        has_permission(&env, &who, perm)
    }

    /// Returns the current per-address rate limit (#878).
    pub fn get_rate_limit(env: Env) -> RateLimit {
        rate_limit(&env)
    }

    /// Requires `ConfigureLimits`: sets the per-address `create_will` rate
    /// limit (#878).
    pub fn set_rate_limit(env: Env, caller: Address, max_ops: u32, window_secs: u64) {
        require_permission(&env, &caller, Permission::ConfigureLimits);
        set_rate_limit(
            &env,
            RateLimit {
                max_ops,
                window_secs,
            },
        );
    }

    /// Returns the current `create_will` operation window (#877).
    pub fn get_operation_window(env: Env) -> OperationWindow {
        window(&env)
    }

    /// Requires `ConfigureWindow`: sets the UTC hour-of-day window during
    /// which `create_will` is allowed (#877).
    pub fn set_operation_window(env: Env, caller: Address, start_hour: u32, end_hour: u32) {
        require_permission(&env, &caller, Permission::ConfigureWindow);
        set_window(
            &env,
            OperationWindow {
                start_hour,
                end_hour,
            },
        );
    }

    /// Owner-only: registers the ed25519 public key used to authorize
    /// `signed_check_in` for `will_id` (#870).
    pub fn set_signing_key(env: Env, will_id: u64, owner: Address, key: BytesN<32>) {
        owner.require_auth();
        let will = crate::load_will(&env, will_id);
        if will.owner != owner {
            panic_with_error!(&env, WillError::NotOwner);
        }
        set_signing_key(&env, will_id, &key);
    }

    /// Returns the next nonce `signed_check_in` expects for `will_id`
    /// (#870).
    pub fn get_signing_nonce(env: Env, will_id: u64) -> u64 {
        next_nonce(&env, will_id)
    }

    /// Checks in on `will_id` using an off-chain ed25519 signature instead
    /// of `require_auth`, so a keeper can submit it on the owner's behalf
    /// without holding the owner's Stellar signing key (#870).
    pub fn signed_check_in(env: Env, will_id: u64, nonce: u64, sig: BytesN<64>) {
        verify_and_consume(&env, will_id, nonce, &sig);
        let mut will = crate::load_will(&env, will_id);
        crate::assert_status(&env, &will, WillStatus::Active, WillError::WillNotActive);
        if will.grace_period_days >= will.checkin_period_days {
            panic_with_error!(&env, WillError::InvalidPeriod);
        }
        let now = env.ledger().timestamp();
        crate::assert_timestamp_progression(&env, &will, now);
        will.last_checkin = now;
        crate::storage::save_will_guardians_unchanged(&env, &will);
        crate::record_transition(
            &env,
            will_id,
            WillStatus::Active,
            WillStatus::Active,
            &will.owner,
            symbol_short!("mk_signin"),
        );
    }
}
