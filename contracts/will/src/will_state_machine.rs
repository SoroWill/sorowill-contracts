//! Explicit will lifecycle state machine (issue #918).
//!
//! [`can_transition`] is the single source of truth for which
//! `WillStatus -> WillStatus` moves are legal. It is a read-only model: the
//! existing entrypoints keep using `status_transition` and are deliberately
//! NOT rewired to this table. [`mk_checked_transition`] is a new entrypoint
//! that lets the owner apply a transition that the table allows (only the
//! non-fund-moving ones, see [`owner_may_apply`]).
//!
//! Error codes live in [`MkError`] (951-999); the other `will_*` modules
//! added alongside this one share that enum.

use soroban_sdk::{contracterror, contractimpl, panic_with_error, symbol_short, Address, Env, Vec};

use crate::{storage, WillContract, WillContractArgs, WillContractClient, WillStatus};

/// Errors for the `mk_*` entrypoints (codes 951-999).
#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum MkError {
    /// The requested status transition is not in the transition table.
    InvalidTransition = 951,
    /// The caller is not the will owner.
    NotOwner = 952,
    /// The transition is legal but moves funds, so it needs its own entrypoint.
    TransitionNotDirect = 953,
    /// No signing key is registered for this will.
    NoSigningKey = 954,
    /// The supplied nonce is not the next expected nonce.
    BadNonce = 955,
    /// A signing key is already registered; rotate it instead.
    KeyAlreadySet = 956,
    /// One or more validation rules failed.
    ValidationFailed = 957,
}

const ALL: [WillStatus; 6] = [
    WillStatus::PendingConfirmation,
    WillStatus::Active,
    WillStatus::Triggered,
    WillStatus::Released,
    WillStatus::Cancelled,
    WillStatus::Settled,
];

/// Returns `true` if the lifecycle allows moving from `from` to `to`.
///
/// Terminal states (`Cancelled`, `Settled`) have no outgoing transitions and
/// a status never "transitions" to itself.
pub fn can_transition(from: WillStatus, to: WillStatus) -> bool {
    matches!(
        (from, to),
        (WillStatus::PendingConfirmation, WillStatus::Active)
            | (WillStatus::PendingConfirmation, WillStatus::Cancelled)
            | (WillStatus::Active, WillStatus::Triggered)
            | (WillStatus::Active, WillStatus::Cancelled)
            | (WillStatus::Active, WillStatus::Released)
            | (WillStatus::Triggered, WillStatus::Active)
            | (WillStatus::Triggered, WillStatus::Released)
            | (WillStatus::Released, WillStatus::Settled)
    )
}

/// Returns `true` for statuses with no outgoing transitions.
pub fn is_terminal(status: WillStatus) -> bool {
    !ALL.iter().any(|to| can_transition(status, *to))
}

/// Transitions the owner may apply directly through `mk_checked_transition`.
/// Everything that moves funds (cancel, release) goes through its dedicated
/// entrypoint instead.
fn owner_may_apply(from: WillStatus, to: WillStatus) -> bool {
    matches!(
        (from, to),
        (WillStatus::PendingConfirmation, WillStatus::Active)
            | (WillStatus::Released, WillStatus::Settled)
    )
}

#[contractimpl]
impl WillContract {
    /// Read-only: whether `from -> to` is a legal lifecycle transition.
    pub fn mk_can_transition(_env: Env, from: WillStatus, to: WillStatus) -> bool {
        can_transition(from, to)
    }

    /// Read-only: the statuses reachable in one step from `from`.
    pub fn mk_next_states(env: Env, from: WillStatus) -> Vec<WillStatus> {
        let mut out = Vec::new(&env);
        for to in ALL.iter() {
            if can_transition(from, *to) {
                out.push_back(*to);
            }
        }
        out
    }

    /// Read-only: whether `status` is terminal.
    pub fn mk_is_terminal(_env: Env, status: WillStatus) -> bool {
        is_terminal(status)
    }

    /// Owner applies a table-approved, non-fund-moving transition.
    ///
    /// Fails with `InvalidTransition` if the table forbids the move, or
    /// `TransitionNotDirect` if it is legal but must use its own entrypoint.
    pub fn mk_checked_transition(env: Env, will_id: u64, owner: Address, to: WillStatus) {
        owner.require_auth();
        let mut will = match storage::load_will(&env, will_id) {
            Ok(w) => w,
            Err(e) => panic_with_error!(&env, e),
        };
        if will.owner != owner {
            panic_with_error!(&env, MkError::NotOwner);
        }
        let from = will.status;
        if !can_transition(from, to) {
            panic_with_error!(&env, MkError::InvalidTransition);
        }
        if !owner_may_apply(from, to) {
            panic_with_error!(&env, MkError::TransitionNotDirect);
        }
        will.status = to;
        storage::save_will_guardians_unchanged(&env, &will);
        #[allow(deprecated)] // TODO: migrate to #[contractevent] (#918 follow-up)
        env.events()
            .publish((symbol_short!("mk_state"), will_id), (from, to));
    }
}
