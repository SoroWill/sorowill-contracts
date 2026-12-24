//! Expiration handling for wills (issue #919).
//!
//! The owner may set an optional expiry timestamp on a will. Expiry is
//! detected by a view (`vr_is_expired`) and by an explicit `vr_check_expiry`
//! call that emits a one-shot `vr_expire` alert event. The owner can renew by
//! moving the expiry forward, bounded by [`VR_MAX_EXPIRY_SECS`].
//!
//! Stand-in: expiry is informational. It does not change the will status or
//! block check-ins and distribution; off-chain keepers consume the alert.

use soroban_sdk::{contractimpl, panic_with_error, symbol_short, Address, Env};

use crate::will_access::{load, require_role, VrError, VrKey, VrRole};
use crate::{WillContract, WillContractArgs, WillContractClient, WillStatus};

/// Maximum distance of an expiry from the current ledger time (10 years).
pub const VR_MAX_EXPIRY_SECS: u64 = 315_360_000;

fn expiry_of(env: &Env, will_id: u64) -> Option<u64> {
    env.storage().persistent().get(&VrKey::Expiry(will_id))
}

fn assert_live(env: &Env, status: WillStatus) {
    if matches!(
        status,
        WillStatus::Released | WillStatus::Cancelled | WillStatus::Settled
    ) {
        panic_with_error!(env, VrError::NotEditable);
    }
}

fn assert_bounds(env: &Env, when: u64) {
    let now = env.ledger().timestamp();
    if when <= now || when > now.saturating_add(VR_MAX_EXPIRY_SECS) {
        panic_with_error!(env, VrError::InvalidExpiry);
    }
}

#[contractimpl]
impl WillContract {
    /// Sets the initial expiry. Owner only; fails if one is already set.
    #[allow(deprecated)]
    pub fn vr_set_expiry(env: Env, will_id: u64, caller: Address, expires_at: u64) {
        let will = load(&env, will_id);
        require_role(&env, &will, &caller, &[]);
        assert_live(&env, will.status);
        assert_bounds(&env, expires_at);
        if expiry_of(&env, will_id).is_some() {
            panic_with_error!(&env, VrError::RenewalNotLater);
        }
        env.storage()
            .persistent()
            .set(&VrKey::Expiry(will_id), &expires_at);
        env.events()
            .publish((symbol_short!("vr_setexp"), will_id), expires_at);
        crate::will_audit::record(&env, will_id, &caller, symbol_short!("set_exp"));
    }

    /// Returns the configured expiry timestamp, if any.
    pub fn vr_get_expiry(env: Env, will_id: u64) -> Option<u64> {
        expiry_of(&env, will_id)
    }

    /// `true` when an expiry is set and the ledger time has reached it.
    pub fn vr_is_expired(env: Env, will_id: u64) -> bool {
        match expiry_of(&env, will_id) {
            Some(at) => env.ledger().timestamp() >= at,
            None => false,
        }
    }

    /// Seconds until expiry (0 once expired), or `None` when no expiry is set.
    pub fn vr_time_to_expiry(env: Env, will_id: u64) -> Option<u64> {
        expiry_of(&env, will_id).map(|at| at.saturating_sub(env.ledger().timestamp()))
    }

    /// Detects expiry and, the first time it is seen, emits a `vr_expire`
    /// alert event. Callable by the owner or any granted role. Returns whether
    /// the will is expired.
    #[allow(deprecated)]
    pub fn vr_check_expiry(env: Env, will_id: u64, caller: Address) -> bool {
        let will = load(&env, will_id);
        require_role(
            &env,
            &will,
            &caller,
            &[VrRole::Executor, VrRole::Auditor, VrRole::Guardian],
        );
        let at = match expiry_of(&env, will_id) {
            Some(at) => at,
            None => panic_with_error!(&env, VrError::NoExpiry),
        };
        let now = env.ledger().timestamp();
        if now < at {
            return false;
        }
        let alerted: bool = env
            .storage()
            .persistent()
            .get(&VrKey::ExpiryAlerted(will_id))
            .unwrap_or(false);
        if !alerted {
            env.storage()
                .persistent()
                .set(&VrKey::ExpiryAlerted(will_id), &true);
            env.events()
                .publish((symbol_short!("vr_expire"), will_id), (at, now));
            crate::will_audit::record(&env, will_id, &caller, symbol_short!("expired"));
        }
        true
    }

    /// Moves the expiry forward and re-arms the alert. Owner only.
    #[allow(deprecated)]
    pub fn vr_renew_expiry(env: Env, will_id: u64, caller: Address, new_expires_at: u64) {
        let will = load(&env, will_id);
        require_role(&env, &will, &caller, &[]);
        assert_live(&env, will.status);
        let current = match expiry_of(&env, will_id) {
            Some(at) => at,
            None => panic_with_error!(&env, VrError::NoExpiry),
        };
        if new_expires_at <= current {
            panic_with_error!(&env, VrError::RenewalNotLater);
        }
        assert_bounds(&env, new_expires_at);
        env.storage()
            .persistent()
            .set(&VrKey::Expiry(will_id), &new_expires_at);
        env.storage()
            .persistent()
            .remove(&VrKey::ExpiryAlerted(will_id));
        env.events()
            .publish((symbol_short!("vr_renew"), will_id), new_expires_at);
        crate::will_audit::record(&env, will_id, &caller, symbol_short!("renew"));
    }
}
