//! Multisig control of a will (#876).
//!
//! - **Multisig support.** [`configure`] sets a will's signer list (at most
//!   [`MAX_SIGNERS`], no duplicates) and threshold (`1..=signers`).
//! - **Signature coordination.** A signer [`propose`]s an operation, given as
//!   a 32-byte hash of the call it authorizes. Other signers [`approve`] it,
//!   each with their own `require_auth`. The proposer's approval counts
//!   automatically.
//! - **Quorum enforcement.** [`execute`] succeeds only once approvals reach
//!   the threshold, and only for the exact operation hash. It consumes the
//!   operation, so it cannot be executed twice. Reconfiguring the signers
//!   invalidates every open operation through a config epoch.

use soroban_sdk::{contracttype, Address, BytesN, Env, Vec};

use crate::errors::WillError;

pub const MAX_SIGNERS: u32 = 10;

#[contracttype]
#[derive(Clone)]
enum MultisigKey {
    Config(u64),
    NextOp(u64),
    Op(u64, u32),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigConfig {
    pub signers: Vec<Address>,
    pub threshold: u32,
    /// Bumped on every reconfiguration.
    pub epoch: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisigOp {
    pub op_hash: BytesN<32>,
    pub approvals: Vec<Address>,
    pub epoch: u32,
}

/// The will's multisig config, if any.
pub fn config(env: &Env, will_id: u64) -> Option<MultisigConfig> {
    env.storage()
        .persistent()
        .get(&MultisigKey::Config(will_id))
}

/// Sets the signers and threshold. The entrypoint authorizes the change (the
/// owner for a first setup, an executed multisig operation afterwards).
pub fn configure(
    env: &Env,
    will_id: u64,
    signers: Vec<Address>,
    threshold: u32,
) -> Result<MultisigConfig, WillError> {
    let n = signers.len();
    if n == 0 || n > MAX_SIGNERS || threshold == 0 || threshold > n {
        return Err(WillError::InvalidMultisigConfig);
    }
    for (i, s) in signers.iter().enumerate() {
        if signers.first_index_of(&s) != Some(i as u32) {
            return Err(WillError::InvalidMultisigConfig);
        }
    }
    let epoch = config(env, will_id).map(|c| c.epoch + 1).unwrap_or(1);
    let cfg = MultisigConfig {
        signers,
        threshold,
        epoch,
    };
    env.storage()
        .persistent()
        .set(&MultisigKey::Config(will_id), &cfg);
    Ok(cfg)
}

fn signer_config(env: &Env, will_id: u64, signer: &Address) -> Result<MultisigConfig, WillError> {
    let cfg = config(env, will_id).ok_or(WillError::InvalidMultisigConfig)?;
    if !cfg.signers.contains(signer) {
        return Err(WillError::NotMultisigSigner);
    }
    Ok(cfg)
}

fn load_op(
    env: &Env,
    will_id: u64,
    op_id: u32,
    cfg: &MultisigConfig,
) -> Result<MultisigOp, WillError> {
    let op: MultisigOp = env
        .storage()
        .persistent()
        .get(&MultisigKey::Op(will_id, op_id))
        .ok_or(WillError::MultisigOpNotFound)?;
    if op.epoch != cfg.epoch {
        return Err(WillError::MultisigOpNotFound);
    }
    Ok(op)
}

/// Opens an operation and returns its id; the proposer's approval counts.
pub fn propose(
    env: &Env,
    will_id: u64,
    proposer: &Address,
    op_hash: BytesN<32>,
) -> Result<u32, WillError> {
    proposer.require_auth();
    let cfg = signer_config(env, will_id, proposer)?;
    let id = env
        .storage()
        .persistent()
        .get::<_, u32>(&MultisigKey::NextOp(will_id))
        .unwrap_or(0)
        + 1;
    env.storage()
        .persistent()
        .set(&MultisigKey::NextOp(will_id), &id);
    let mut approvals = Vec::new(env);
    approvals.push_back(proposer.clone());
    env.storage().persistent().set(
        &MultisigKey::Op(will_id, id),
        &MultisigOp {
            op_hash,
            approvals,
            epoch: cfg.epoch,
        },
    );
    Ok(id)
}

/// Adds `signer`'s approval and returns the approval count.
pub fn approve(env: &Env, will_id: u64, op_id: u32, signer: &Address) -> Result<u32, WillError> {
    signer.require_auth();
    let cfg = signer_config(env, will_id, signer)?;
    let mut op = load_op(env, will_id, op_id, &cfg)?;
    if op.approvals.contains(signer) {
        return Err(WillError::AlreadyVoted);
    }
    op.approvals.push_back(signer.clone());
    env.storage()
        .persistent()
        .set(&MultisigKey::Op(will_id, op_id), &op);
    Ok(op.approvals.len())
}

/// Consumes the operation once it has enough approvals and matches
/// `op_hash`. The caller then performs the authorized action.
pub fn execute(env: &Env, will_id: u64, op_id: u32, op_hash: &BytesN<32>) -> Result<(), WillError> {
    let cfg = config(env, will_id).ok_or(WillError::InvalidMultisigConfig)?;
    let op = load_op(env, will_id, op_id, &cfg)?;
    if &op.op_hash != op_hash {
        return Err(WillError::MultisigOpNotFound);
    }
    if op.approvals.len() < cfg.threshold {
        return Err(WillError::MultisigQuorumNotMet);
    }
    env.storage()
        .persistent()
        .remove(&MultisigKey::Op(will_id, op_id));
    Ok(())
}
