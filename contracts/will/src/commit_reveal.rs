//! Front-running protection by commit-reveal and randomized ordering (#867).
//!
//! - **Commit-reveal.** A caller first commits to
//!   `sha256(committer_xdr || payload || salt)` with [`commit`], which reveals
//!   nothing about the payload. After at least `min_delay` seconds, and before
//!   `reveal_window` seconds have passed, [`reveal`] checks the payload and
//!   salt against the commitment and consumes it. An observer who copies the
//!   payload from the reveal transaction is too late: their own commitment
//!   would need to wait out the delay.
//! - **Order randomization.** [`randomized_order`] shuffles a batch (for
//!   example, the wills a keeper processes in one call) with the host's PRNG,
//!   so a submitter cannot choose who is processed first.
//! - **Price protection** for the revealed action uses
//!   [`crate::mev_guard::check_slippage`] and `check_deadline`.

use soroban_sdk::{contracttype, xdr::ToXdr, Address, Bytes, BytesN, Env, Vec};

use crate::errors::WillError;

#[contracttype]
#[derive(Clone)]
enum CommitKey {
    /// `(committer, commitment_id)` -> commitment.
    Commitment(Address, u32),
    /// `(committer)` -> last id handed out.
    NextId(Address),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Commitment {
    pub hash: BytesN<32>,
    pub committed_at: u64,
    /// Earliest reveal time.
    pub reveal_after: u64,
    /// Reveals at or after this time fail with `CommitmentExpired`.
    pub reveal_before: u64,
}

/// The commitment hash a client computes off-chain:
/// `sha256(committer.to_xdr() || payload || salt)`. Binding the committer
/// stops another account from replaying someone else's commitment.
pub fn commitment_hash(
    env: &Env,
    committer: &Address,
    payload: &Bytes,
    salt: &BytesN<32>,
) -> BytesN<32> {
    let mut data = committer.clone().to_xdr(env);
    data.append(payload);
    data.append(&Bytes::from(salt.clone()));
    env.crypto().sha256(&data).into()
}

/// Stores a commitment and returns its id. `committer` must authorize.
pub fn commit(
    env: &Env,
    committer: &Address,
    hash: BytesN<32>,
    min_delay: u64,
    reveal_window: u64,
) -> u32 {
    committer.require_auth();
    let next_key = CommitKey::NextId(committer.clone());
    let id = env
        .storage()
        .persistent()
        .get::<_, u32>(&next_key)
        .unwrap_or(0)
        .saturating_add(1);
    env.storage().persistent().set(&next_key, &id);
    let now = env.ledger().timestamp();
    let reveal_after = now.saturating_add(min_delay);
    env.storage().persistent().set(
        &CommitKey::Commitment(committer.clone(), id),
        &Commitment {
            hash,
            committed_at: now,
            reveal_after,
            reveal_before: reveal_after.saturating_add(reveal_window),
        },
    );
    id
}

/// Verifies and consumes a commitment.
///
/// # Errors
/// - [`WillError::CommitmentNotFound`] for an unknown or consumed id.
/// - [`WillError::RevealTooEarly`] before `reveal_after`.
/// - [`WillError::CommitmentExpired`] at or after `reveal_before` (the
///   expired commitment is deleted).
/// - [`WillError::CommitmentMismatch`] if payload and salt do not match.
pub fn reveal(
    env: &Env,
    committer: &Address,
    commitment_id: u32,
    payload: &Bytes,
    salt: &BytesN<32>,
) -> Result<(), WillError> {
    committer.require_auth();
    let key = CommitKey::Commitment(committer.clone(), commitment_id);
    let commitment: Commitment = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(WillError::CommitmentNotFound)?;
    let now = env.ledger().timestamp();
    if now < commitment.reveal_after {
        return Err(WillError::RevealTooEarly);
    }
    if now >= commitment.reveal_before {
        env.storage().persistent().remove(&key);
        return Err(WillError::CommitmentExpired);
    }
    if commitment_hash(env, committer, payload, salt) != commitment.hash {
        return Err(WillError::CommitmentMismatch);
    }
    env.storage().persistent().remove(&key);
    Ok(())
}

/// The stored commitment, if any.
pub fn get(env: &Env, committer: &Address, commitment_id: u32) -> Option<Commitment> {
    env.storage()
        .persistent()
        .get(&CommitKey::Commitment(committer.clone(), commitment_id))
}

/// Returns `items` in an order drawn from the host PRNG.
pub fn randomized_order(env: &Env, items: Vec<u64>) -> Vec<u64> {
    let mut shuffled = items;
    env.prng().shuffle(&mut shuffled);
    shuffled
}
