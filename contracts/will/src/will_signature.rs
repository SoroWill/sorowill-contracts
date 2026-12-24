//! Signed owner approvals (issue #917).
//!
//! The owner registers an ed25519 public key for a will. Anyone can then
//! submit an off-chain signed approval of a named action via
//! [`WillContract::mk_verify_approval`]; the contract checks the signature
//! with `env.crypto().ed25519_verify`, enforces a strictly sequential nonce
//! (replay protection) and emits an event.
//!
//! This is separate from the check-in replay guard in `guards` (own key slot,
//! own nonce counter, domain-separated message), so the two cannot interfere.
//! The approval is a verified attestation only: no existing entrypoint
//! consumes it yet, which is deliberate scope-limiting.

use soroban_sdk::{
    contractimpl, contracttype, panic_with_error, symbol_short, xdr::ToXdr, Address, Bytes, BytesN,
    Env, Symbol,
};

use crate::will_state_machine::MkError;
use crate::{storage, WillContract, WillContractArgs, WillContractClient};

/// Storage keys for the signature module.
#[contracttype]
#[derive(Clone)]
pub enum MkKey {
    SigKey(u64),
    SigNonce(u64),
}

/// Domain separator prefixed to every signed message.
const DOMAIN: &[u8] = b"mk_approval_v1";

fn owned(env: &Env, will_id: u64, owner: &Address) {
    owner.require_auth();
    let will = match storage::load_will(env, will_id) {
        Ok(w) => w,
        Err(e) => panic_with_error!(env, e),
    };
    if will.owner != *owner {
        panic_with_error!(env, MkError::NotOwner);
    }
}

fn key_of(env: &Env, will_id: u64) -> Option<BytesN<32>> {
    env.storage().persistent().get(&MkKey::SigKey(will_id))
}

fn nonce_of(env: &Env, will_id: u64) -> u64 {
    env.storage()
        .persistent()
        .get(&MkKey::SigNonce(will_id))
        .unwrap_or(0)
}

/// Message that must be signed:
/// `DOMAIN || xdr(contract) || will_id_be || nonce_be || xdr(action)`.
/// Binding the contract address prevents cross-deployment replay.
fn message(env: &Env, will_id: u64, action: &Symbol, nonce: u64) -> Bytes {
    let mut m = Bytes::from_slice(env, DOMAIN);
    m.append(&env.current_contract_address().to_xdr(env));
    m.extend_from_array(&will_id.to_be_bytes());
    m.extend_from_array(&nonce.to_be_bytes());
    m.append(&action.clone().to_xdr(env));
    m
}

#[contractimpl]
impl WillContract {
    /// Registers the approval key for `will_id`. Owner only; fails with
    /// `KeyAlreadySet` if one exists (use `mk_rotate_signing_key`).
    pub fn mk_set_signing_key(env: Env, will_id: u64, owner: Address, key: BytesN<32>) {
        owned(&env, will_id, &owner);
        if key_of(&env, will_id).is_some() {
            panic_with_error!(&env, MkError::KeyAlreadySet);
        }
        env.storage()
            .persistent()
            .set(&MkKey::SigKey(will_id), &key);
        #[allow(deprecated)] // TODO: migrate to #[contractevent] (#917 follow-up)
        env.events()
            .publish((symbol_short!("mk_keyset"), will_id), key);
    }

    /// Replaces the approval key. Owner only. The nonce counter is kept, so
    /// signatures made for earlier nonces stay unusable.
    pub fn mk_rotate_signing_key(env: Env, will_id: u64, owner: Address, new_key: BytesN<32>) {
        owned(&env, will_id, &owner);
        if key_of(&env, will_id).is_none() {
            panic_with_error!(&env, MkError::NoSigningKey);
        }
        env.storage()
            .persistent()
            .set(&MkKey::SigKey(will_id), &new_key);
        #[allow(deprecated)] // TODO: migrate to #[contractevent] (#917 follow-up)
        env.events()
            .publish((symbol_short!("mk_keyrot"), will_id), new_key);
    }

    /// Removes the approval key. Owner only.
    pub fn mk_revoke_signing_key(env: Env, will_id: u64, owner: Address) {
        owned(&env, will_id, &owner);
        if key_of(&env, will_id).is_none() {
            panic_with_error!(&env, MkError::NoSigningKey);
        }
        env.storage().persistent().remove(&MkKey::SigKey(will_id));
        #[allow(deprecated)] // TODO: migrate to #[contractevent] (#917 follow-up)
        env.events()
            .publish((symbol_short!("mk_keyrev"), will_id), ());
    }

    /// Returns the registered approval key, if any.
    pub fn mk_get_signing_key(env: Env, will_id: u64) -> Option<BytesN<32>> {
        key_of(&env, will_id)
    }

    /// Returns the nonce the next approval must use.
    pub fn mk_next_sig_nonce(env: Env, will_id: u64) -> u64 {
        nonce_of(&env, will_id)
    }

    /// Returns the exact bytes an off-chain signer must sign.
    pub fn mk_approval_message(env: Env, will_id: u64, action: Symbol, nonce: u64) -> Bytes {
        message(&env, will_id, &action, nonce)
    }

    /// Verifies a signed approval of `action` and consumes `nonce`.
    ///
    /// Fails with `NoSigningKey` (no key), `BadNonce` (replayed or
    /// out-of-order) or a host crypto error (bad signature). No owner auth is
    /// needed: the signature is the authorisation.
    pub fn mk_verify_approval(
        env: Env,
        will_id: u64,
        action: Symbol,
        nonce: u64,
        signature: BytesN<64>,
    ) {
        let key = match key_of(&env, will_id) {
            Some(k) => k,
            None => panic_with_error!(&env, MkError::NoSigningKey),
        };
        if nonce != nonce_of(&env, will_id) {
            panic_with_error!(&env, MkError::BadNonce);
        }
        env.crypto()
            .ed25519_verify(&key, &message(&env, will_id, &action, nonce), &signature);
        env.storage()
            .persistent()
            .set(&MkKey::SigNonce(will_id), &(nonce + 1));
        #[allow(deprecated)] // TODO: migrate to #[contractevent] (#917 follow-up)
        env.events()
            .publish((symbol_short!("mk_signed"), will_id), (action, nonce));
    }
}
