//! Contract isolation levels for sensitive multi-step operations (#957).
//!
//! Soroban invocations already run atomically within a single transaction,
//! but several entry points in this crate perform multiple storage reads and
//! writes across helper calls (e.g. loading a will, mutating it, and saving
//! it back). Without an explicit guard, a re-entrant or overlapping call that
//! targets the *same* will while one of these multi-step operations is still
//! "in flight" within the same host invocation could observe or clobber
//! partially-updated state.
//!
//! This module gives callers an explicit, cheap isolation primitive: before
//! starting a sensitive sequence of reads/writes against a will, acquire an
//! isolation lock for it at the desired [`IsolationLevel`]; release it when
//! done. A conflicting acquisition attempt while the lock is held returns
//! [`WillError::IsolationConflict`] instead of silently interleaving.
//!
//! # Isolation levels
//!
//! - [`IsolationLevel::ReadOnly`] — multiple readers may hold the lock
//!   concurrently; a writer is blocked while any reader holds it.
//! - [`IsolationLevel::Exclusive`] — only one holder (reader or writer) is
//!   allowed at a time; any other acquisition attempt conflicts.
//!
//! # Performance
//!
//! The lock state is a single small persistent entry per will
//! (`DataKey::IsolationLock`-equivalent key below), so acquiring/releasing it
//! costs one storage read and one write — negligible next to the cost of the
//! operation it guards.

use soroban_sdk::{contracttype, Env};

use crate::errors::WillError;

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IsolationLevel {
    /// Any number of readers may hold the lock simultaneously.
    ReadOnly,
    /// Exactly one holder (reader or writer) at a time.
    Exclusive,
}

#[contracttype]
#[derive(Clone)]
enum IsolationKey {
    /// `(will_id)` -> current lock state, if any.
    Lock(u64),
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LockState {
    level: IsolationLevel,
    /// Number of concurrent holders. Always 1 for `Exclusive`; may be > 1 for
    /// `ReadOnly`.
    holders: u32,
}

/// Attempts to acquire an isolation lock for `will_id` at `level`.
///
/// Returns `Ok(())` on success. Returns
/// [`WillError::IsolationConflict`] if the requested level conflicts with an
/// already-held lock:
/// - an `Exclusive` request always conflicts with any existing lock;
/// - a `ReadOnly` request conflicts only with an existing `Exclusive` lock.
pub fn acquire_lock(env: &Env, will_id: u64, level: IsolationLevel) -> Result<(), WillError> {
    let key = IsolationKey::Lock(will_id);
    let existing: Option<LockState> = env.storage().temporary().get(&key);

    let next = match existing {
        None => LockState { level, holders: 1 },
        Some(state) => {
            let conflict = matches!(level, IsolationLevel::Exclusive)
                || matches!(state.level, IsolationLevel::Exclusive);
            if conflict {
                return Err(WillError::IsolationConflict);
            }
            LockState {
                level: IsolationLevel::ReadOnly,
                holders: state.holders + 1,
            }
        }
    };

    env.storage().temporary().set(&key, &next);
    // A short-lived guard: one ledger is enough to cover a single
    // invocation, and callers always release explicitly when done.
    env.storage().temporary().extend_ttl(&key, 1, 1);
    Ok(())
}

/// Releases one holder of the isolation lock for `will_id`.
///
/// Safe to call even if no lock is held (a no-op). When the holder count
/// reaches zero, the lock entry is removed entirely.
pub fn release_lock(env: &Env, will_id: u64) {
    let key = IsolationKey::Lock(will_id);
    let Some(state) = env.storage().temporary().get::<_, LockState>(&key) else {
        return;
    };
    if state.holders <= 1 {
        env.storage().temporary().remove(&key);
    } else {
        env.storage().temporary().set(
            &key,
            &LockState {
                level: state.level,
                holders: state.holders - 1,
            },
        );
    }
}

/// Returns `true` if `will_id` currently has any isolation lock held.
pub fn is_locked(env: &Env, will_id: u64) -> bool {
    env.storage()
        .temporary()
        .has(&IsolationKey::Lock(will_id))
}

/// Runs `f` while holding an isolation lock for `will_id` at `level`,
/// releasing the lock afterwards regardless of whether `f` succeeds.
pub fn with_isolation<T>(
    env: &Env,
    will_id: u64,
    level: IsolationLevel,
    f: impl FnOnce() -> Result<T, WillError>,
) -> Result<T, WillError> {
    acquire_lock(env, will_id, level)?;
    let result = f();
    release_lock(env, will_id);
    result
}
