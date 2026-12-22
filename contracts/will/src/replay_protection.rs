//! Generic replay protection primitives (#960).
//!
//! The crate already has two bespoke replay guards: the check-in signature
//! guard in [`crate::guards`] and the off-chain approval flow in
//! [`crate::will_signature`] (`mk_*`, issue #917) — both track a strictly
//! sequential nonce per will and verify an ed25519 signature over a
//! domain-separated message before accepting it. Those satisfy #960's
//! acceptance criteria for the entry points they cover.
//!
//! This module factors the same pattern into a small, reusable primitive —
//! per-address (rather than per-will) nonce tracking plus ed25519
//! verification — for any future entry point that needs replay protection
//! without wiring up its own storage keys and message format from scratch.

use soroban_sdk::{xdr::ToXdr, Address, Bytes, BytesN, Env};

use crate::errors::WillError;

const DOMAIN: &[u8] = b"replay_protection_v1";

#[soroban_sdk::contracttype]
#[derive(Clone)]
enum ReplayKey {
    /// `(address)` -> the next nonce that address must use.
    Nonce(Address),
}

/// Returns the next nonce `address` must use for a protected call.
pub fn next_nonce(env: &Env, address: &Address) -> u64 {
    env.storage()
        .persistent()
        .get(&ReplayKey::Nonce(address.clone()))
        .unwrap_or(0)
}

/// Builds the domain-separated message a caller must sign:
/// `DOMAIN || xdr(contract) || xdr(address) || nonce_be || payload`.
/// Binding the contract address and signer prevents cross-deployment and
/// cross-account replay.
pub fn message(env: &Env, address: &Address, nonce: u64, payload: &Bytes) -> Bytes {
    let mut m = Bytes::from_slice(env, DOMAIN);
    m.append(&env.current_contract_address().to_xdr(env));
    m.append(&address.clone().to_xdr(env));
    m.extend_from_array(&nonce.to_be_bytes());
    m.append(payload);
    m
}

/// Verifies that `signature` is a valid ed25519 signature by `signer_key`
/// over `message(env, address, nonce, payload)`, and that `nonce` is exactly
/// the next nonce expected for `address`.
///
/// On success, advances the stored nonce for `address` so the same
/// `(nonce, signature)` pair can never be accepted again — this is the
/// attack-prevention step: a captured, previously-valid call replayed later
/// is rejected with [`WillError::NonceAlreadyUsed`] because the expected
/// nonce has already moved on.
///
/// The signature itself is checked with `env.crypto().ed25519_verify`, which
/// panics on a host-level crypto failure (consistent with how
/// `guards`/`will_signature` already handle a bad signature) rather than
/// returning a typed error — so a genuinely malformed signature never
/// reaches [`WillError::InvalidReplaySignature`] in practice; that variant
/// exists for callers that want to pre-validate rather than rely on the host
/// panic.
pub fn verify_and_consume(
    env: &Env,
    address: &Address,
    nonce: u64,
    payload: &Bytes,
    signer_key: &BytesN<32>,
    signature: &BytesN<64>,
) -> Result<(), WillError> {
    let expected = next_nonce(env, address);
    if nonce != expected {
        return Err(WillError::NonceAlreadyUsed);
    }

    env.crypto().ed25519_verify(
        signer_key,
        &message(env, address, nonce, payload),
        signature,
    );

    env.storage()
        .persistent()
        .set(&ReplayKey::Nonce(address.clone()), &(nonce + 1));
    Ok(())
}
