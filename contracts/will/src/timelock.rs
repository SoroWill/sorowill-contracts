//! Time-lock mechanism for contract operations (#961).
//!
//! An owner may schedule a privileged operation (currently `cancel_will`) to
//! run only after a configurable delay. The operation is stored as a
//! [`TimelockOperation`] keyed by a monotonically increasing id, and can be
//! executed once `env.ledger().timestamp() >= ready_at`, or cancelled by the
//! scheduler before execution.

use soroban_sdk::{contracttype, Address, Env};

use crate::errors::WillError;
use crate::storage;

/// Minimum delay (in seconds) accepted by `schedule_operation`.
pub const MIN_TIMELOCK_DELAY_SECS: u64 = 60;
/// Maximum delay (in seconds) accepted by `schedule_operation` (30 days).
pub const MAX_TIMELOCK_DELAY_SECS: u64 = 30 * 86_400;

/// The kind of operation a time-lock entry will execute.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TimelockStatus {
    /// Waiting for its delay to elapse.
    Pending,
    /// Delay elapsed; ready to be executed.
    Ready,
    /// Executed successfully.
    Executed,
    /// Cancelled by the scheduler before execution.
    Cancelled,
}

/// A scheduled, delayed contract operation (#961).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelockOperation {
    /// Id of the will the operation targets.
    pub will_id: u64,
    /// Address that scheduled the operation (and may cancel it).
    pub scheduler: Address,
    /// Ledger timestamp at which the operation was scheduled.
    pub scheduled_at: u64,
    /// Ledger timestamp at which the operation becomes executable.
    pub ready_at: u64,
    /// Current lifecycle status of the operation.
    pub status: TimelockStatus,
}

/// Validates a requested delay against the permitted bounds.
pub fn validate_delay(env: &Env, delay_secs: u64) -> Result<(), WillError> {
    if delay_secs < MIN_TIMELOCK_DELAY_SECS || delay_secs > MAX_TIMELOCK_DELAY_SECS {
        let _ = env;
        return Err(WillError::InvalidTimelockDelay);
    }
    Ok(())
}

/// Schedules a new time-locked operation for `will_id`, returning its id.
pub fn schedule(
    env: &Env,
    will_id: u64,
    scheduler: &Address,
    delay_secs: u64,
) -> Result<u64, WillError> {
    validate_delay(env, delay_secs)?;
    let now = env.ledger().timestamp();
    let id = storage::next_timelock_id(env);
    let op = TimelockOperation {
        will_id,
        scheduler: scheduler.clone(),
        scheduled_at: now,
        ready_at: now.saturating_add(delay_secs),
        status: TimelockStatus::Pending,
    };
    storage::set_timelock(env, id, &op);
    Ok(id)
}

/// Loads a pending operation, returning [`WillError::TimelockNotFound`] if it
/// does not exist or has already been executed/cancelled.
pub fn load_pending(env: &Env, timelock_id: u64) -> Result<TimelockOperation, WillError> {
    match storage::get_timelock(env, timelock_id) {
        Some(op) if op.status == TimelockStatus::Pending => Ok(op),
        _ => Err(WillError::TimelockNotFound),
    }
}

/// Returns `true` when `op`'s delay has elapsed at the current ledger time.
pub fn is_ready(env: &Env, op: &TimelockOperation) -> bool {
    env.ledger().timestamp() >= op.ready_at
}

/// Cancels a pending operation, removing it from storage.
pub fn cancel(env: &Env, timelock_id: u64, caller: &Address) -> Result<(), WillError> {
    let op = load_pending(env, timelock_id)?;
    if &op.scheduler != caller {
        return Err(WillError::NotTimelockScheduler);
    }
    storage::remove_timelock(env, timelock_id);
    Ok(())
}

/// Marks a pending operation as executed and removes it from storage.
pub fn mark_executed(env: &Env, timelock_id: u64) -> Result<(), WillError> {
    storage::remove_timelock(env, timelock_id);
    Ok(())
}
