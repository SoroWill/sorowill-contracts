#![cfg(test)]

//! Tests for issue #917: signed approvals (`will_signature`).

use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{symbol_short, testutils::Address as _, Address, BytesN, Env};

use crate::makeem_state_machine_test::setup;
use crate::WillContractClient;

fn pubkey(env: &Env, sk: &SigningKey) -> BytesN<32> {
    BytesN::from_array(env, &sk.verifying_key().to_bytes())
}

fn sign(
    env: &Env,
    client: &WillContractClient,
    sk: &SigningKey,
    will_id: u64,
    nonce: u64,
) -> BytesN<64> {
    let msg = client.mk_approval_message(&will_id, &symbol_short!("approve"), &nonce);
    BytesN::from_array(
        env,
        &sk.sign(&msg.iter().collect::<std::vec::Vec<u8>>())
            .to_bytes(),
    )
}

#[test]
fn signature_valid_approval_consumes_nonce() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    client.mk_set_signing_key(&will_id, &owner, &pubkey(&env, &sk));
    assert_eq!(client.mk_next_sig_nonce(&will_id), 0);
    let sig = sign(&env, &client, &sk, will_id, 0);
    client.mk_verify_approval(&will_id, &symbol_short!("approve"), &0, &sig);
    assert_eq!(client.mk_next_sig_nonce(&will_id), 1);
}

#[test]
fn signature_replay_is_rejected() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    client.mk_set_signing_key(&will_id, &owner, &pubkey(&env, &sk));
    let sig = sign(&env, &client, &sk, will_id, 0);
    client.mk_verify_approval(&will_id, &symbol_short!("approve"), &0, &sig);
    assert!(client
        .try_mk_verify_approval(&will_id, &symbol_short!("approve"), &0, &sig)
        .is_err());
}

#[test]
fn signature_wrong_key_is_rejected() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let other = SigningKey::from_bytes(&[4u8; 32]);
    client.mk_set_signing_key(&will_id, &owner, &pubkey(&env, &sk));
    let bad = sign(&env, &client, &other, will_id, 0);
    assert!(client
        .try_mk_verify_approval(&will_id, &symbol_short!("approve"), &0, &bad)
        .is_err());
    assert_eq!(client.mk_next_sig_nonce(&will_id), 0);
}

#[test]
fn signature_action_is_bound_to_signature() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    client.mk_set_signing_key(&will_id, &owner, &pubkey(&env, &sk));
    let sig = sign(&env, &client, &sk, will_id, 0);
    assert!(client
        .try_mk_verify_approval(&will_id, &symbol_short!("other"), &0, &sig)
        .is_err());
}

#[test]
fn signature_without_key_is_rejected() {
    let (env, id, _owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sig = BytesN::from_array(&env, &[0u8; 64]);
    assert!(client
        .try_mk_verify_approval(&will_id, &symbol_short!("approve"), &0, &sig)
        .is_err());
}

#[test]
fn signature_key_management_set_rotate_revoke() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let a = SigningKey::from_bytes(&[3u8; 32]);
    let b = SigningKey::from_bytes(&[4u8; 32]);
    assert_eq!(client.mk_get_signing_key(&will_id), None);
    client.mk_set_signing_key(&will_id, &owner, &pubkey(&env, &a));
    assert!(client
        .try_mk_set_signing_key(&will_id, &owner, &pubkey(&env, &b))
        .is_err());
    client.mk_rotate_signing_key(&will_id, &owner, &pubkey(&env, &b));
    assert_eq!(client.mk_get_signing_key(&will_id), Some(pubkey(&env, &b)));
    client.mk_revoke_signing_key(&will_id, &owner);
    assert_eq!(client.mk_get_signing_key(&will_id), None);
    assert!(client.try_mk_revoke_signing_key(&will_id, &owner).is_err());
}

#[test]
fn signature_non_owner_cannot_set_key() {
    let (env, id, _owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let other = Address::generate(&env);
    assert!(client
        .try_mk_set_signing_key(&will_id, &other, &pubkey(&env, &sk))
        .is_err());
}
