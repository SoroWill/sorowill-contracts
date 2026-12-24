#![cfg(test)]

//! Tests for the generic replay-protection primitive (#960).

use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{testutils::Address as _, Address, Bytes, BytesN, Env};

use crate::errors::WillError;
use crate::replay_protection::{message, next_nonce, verify_and_consume};
use crate::WillContract;

fn pubkey(env: &Env, sk: &SigningKey) -> BytesN<32> {
    BytesN::from_array(env, &sk.verifying_key().to_bytes())
}

fn sign(env: &Env, sk: &SigningKey, msg: &Bytes) -> BytesN<64> {
    BytesN::from_array(
        env,
        &sk.sign(&msg.iter().collect::<std::vec::Vec<u8>>())
            .to_bytes(),
    )
}

#[test]
fn first_nonce_is_zero_and_advances_after_use() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let signer = Address::generate(&env);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let key = pubkey(&env, &sk);
    let payload = Bytes::from_slice(&env, b"do-the-thing");

    env.as_contract(&contract_id, || {
        assert_eq!(next_nonce(&env, &signer), 0);

        let msg = message(&env, &signer, 0, &payload);
        let sig = sign(&env, &sk, &msg);
        verify_and_consume(&env, &signer, 0, &payload, &key, &sig).unwrap();

        assert_eq!(next_nonce(&env, &signer), 1);
    });
}

#[test]
fn replaying_a_consumed_nonce_is_rejected() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let signer = Address::generate(&env);
    let sk = SigningKey::from_bytes(&[4u8; 32]);
    let key = pubkey(&env, &sk);
    let payload = Bytes::from_slice(&env, b"transfer");

    env.as_contract(&contract_id, || {
        let msg = message(&env, &signer, 0, &payload);
        let sig = sign(&env, &sk, &msg);
        verify_and_consume(&env, &signer, 0, &payload, &key, &sig).unwrap();

        // Replaying the exact same (nonce, signature) pair must fail: the
        // expected nonce has already advanced past 0.
        assert_eq!(
            verify_and_consume(&env, &signer, 0, &payload, &key, &sig),
            Err(WillError::NonceAlreadyUsed)
        );
    });
}

#[test]
fn out_of_order_nonce_is_rejected() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let signer = Address::generate(&env);
    let sk = SigningKey::from_bytes(&[5u8; 32]);
    let key = pubkey(&env, &sk);
    let payload = Bytes::from_slice(&env, b"vote");

    env.as_contract(&contract_id, || {
        let msg = message(&env, &signer, 5, &payload);
        let sig = sign(&env, &sk, &msg);
        assert_eq!(
            verify_and_consume(&env, &signer, 5, &payload, &key, &sig),
            Err(WillError::NonceAlreadyUsed)
        );
    });
}

#[test]
#[should_panic]
fn a_signature_from_the_wrong_key_is_rejected() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let signer = Address::generate(&env);
    let sk = SigningKey::from_bytes(&[6u8; 32]);
    let other = SigningKey::from_bytes(&[8u8; 32]);
    let key = pubkey(&env, &sk);
    let payload = Bytes::from_slice(&env, b"cancel");

    env.as_contract(&contract_id, || {
        let msg = message(&env, &signer, 0, &payload);
        // Signed with the wrong key entirely.
        let bad_sig = sign(&env, &other, &msg);
        // Host-level ed25519_verify panics on a bad signature, matching the
        // existing guards/will_signature convention.
        let _ = verify_and_consume(&env, &signer, 0, &payload, &key, &bad_sig);
    });
}

#[test]
fn nonces_are_tracked_independently_per_address() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let sk = SigningKey::from_bytes(&[9u8; 32]);
    let key = pubkey(&env, &sk);
    let payload = Bytes::from_slice(&env, b"shared-payload");

    env.as_contract(&contract_id, || {
        let msg = message(&env, &alice, 0, &payload);
        let sig = sign(&env, &sk, &msg);
        verify_and_consume(&env, &alice, 0, &payload, &key, &sig).unwrap();

        assert_eq!(next_nonce(&env, &alice), 1);
        assert_eq!(
            next_nonce(&env, &bob),
            0,
            "bob's nonce is unaffected by alice's use"
        );
    });
}
