//! All-or-nothing execution of a sequence of will mutations (#955).
//!
//! Soroban already rolls back the *entire host transaction* on a panic, so
//! on-chain state is never partially written across a contract invocation.
//! What's missing is a way to compose several *in-contract* mutation steps
//! (each of which can itself fail with a `WillError`) and either commit all
//! of their effects or none — without relying on panicking (which would
//! also discard any events already emitted this invocation). This module
//! provides that: each step runs against a scratch copy of the `Will`, and
//! the copy is only written back to storage once every step has succeeded.

use soroban_sdk::Env;

use crate::errors::WillError;
use crate::storage;
use crate::types::Will;

/// A single mutation step: given the will-in-progress, either mutate it and
/// return `Ok(())`, or return `Err` without mutating (or with partial
/// mutations that will be discarded since the whole batch is scratch state
/// until commit).
pub type Step<'a> = &'a dyn Fn(&mut Will) -> Result<(), WillError>;

/// Runs `steps` in order against a scratch copy of `will_id`'s stored will.
/// If every step succeeds, the mutated will is written back to storage
/// (the commit) and `Ok(())` is returned. If any step fails, storage is
/// left completely untouched and that step's error is returned — the
/// rollback is implicit, since the scratch copy is simply discarded.
pub fn run_atomic(env: &Env, will_id: u64, steps: &[Step]) -> Result<(), WillError> {
    let original = storage::load_will(env, will_id)?;
    let mut scratch = original.clone();

    for step in steps {
        if let Err(e) = step(&mut scratch) {
            // Rollback: scratch is dropped, storage untouched.
            return Err(e);
        }
    }

    storage::save_will(env, &scratch);
    Ok(())
}

/// Convenience wrapper: runs `steps` atomically, mapping any failure to
/// [`WillError::AtomicOperationFailed`] rather than surfacing the original
/// per-step error, for callers that only care that *something* rolled back.
pub fn run_atomic_or_err(env: &Env, will_id: u64, steps: &[Step]) -> Result<(), WillError> {
    run_atomic(env, will_id, steps).map_err(|_| WillError::AtomicOperationFailed)
}
