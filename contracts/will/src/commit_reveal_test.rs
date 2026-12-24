#![cfg(test)]
//! Tests for commit-reveal and randomized ordering (#867).

use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger},
    Address, Bytes, BytesN, Env, Vec,
};

use crate::commit_reveal::{self, commitment_hash};
use crate::errors::WillError;

#[contract]
struct CommitHost;

#[contractimpl]
impl CommitHost {}

const DELAY: u64 = 60;
const WINDOW: u64 = 600;

fn setup(env: &Env) -> (Address, Address, Bytes, BytesN<32>) {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let host = env.register(CommitHost, ());
    let user = Address::generate(env);
    let payload = Bytes::from_slice(env, b"release:42:min_out=990");
    let salt = BytesN::from_array(env, &[7u8; 32]);
    (host, user, payload, salt)
}

fn advance(env: &Env, seconds: u64) {
    env.ledger().with_mut(|l| l.timestamp += seconds);
}

#[test]
fn reveal_after_delay_with_matching_payload_consumes_the_commitment() {
    let env = Env::default();
    let (host, user, payload, salt) = setup(&env);
    let id = env.as_contract(&host, || {
        let hash = commitment_hash(&env, &user, &payload, &salt);
        commit_reveal::commit(&env, &user, hash, DELAY, WINDOW)
    });

    env.as_contract(&host, || {
        assert_eq!(
            commit_reveal::reveal(&env, &user, id, &payload, &salt),
            Err(WillError::RevealTooEarly)
        );
    });
    advance(&env, DELAY);
    env.as_contract(&host, || {
        let wrong = Bytes::from_slice(&env, b"release:42:min_out=0");
        assert_eq!(
            commit_reveal::reveal(&env, &user, id, &wrong, &salt),
            Err(WillError::CommitmentMismatch)
        );
    });
    env.as_contract(&host, || {
        assert_eq!(
            commit_reveal::reveal(&env, &user, id, &payload, &salt),
            Ok(())
        );
    });
    env.as_contract(&host, || {
        assert_eq!(
            commit_reveal::reveal(&env, &user, id, &payload, &salt),
            Err(WillError::CommitmentNotFound),
            "single use"
        );
    });
}

#[test]
fn a_copied_commitment_cannot_be_revealed_by_another_account() {
    let env = Env::default();
    let (host, user, payload, salt) = setup(&env);
    let attacker = Address::generate(&env);
    // The attacker copies the victim's hash into their own commitment.
    let id = env.as_contract(&host, || {
        let hash = commitment_hash(&env, &user, &payload, &salt);
        commit_reveal::commit(&env, &attacker, hash, DELAY, WINDOW)
    });
    advance(&env, DELAY);
    env.as_contract(&host, || {
        assert_eq!(
            commit_reveal::reveal(&env, &attacker, id, &payload, &salt),
            Err(WillError::CommitmentMismatch),
            "the hash binds the committer"
        );
    });
}

#[test]
fn reveal_window_closes() {
    let env = Env::default();
    let (host, user, payload, salt) = setup(&env);
    let id = env.as_contract(&host, || {
        let hash = commitment_hash(&env, &user, &payload, &salt);
        commit_reveal::commit(&env, &user, hash, DELAY, WINDOW)
    });
    advance(&env, DELAY + WINDOW);
    env.as_contract(&host, || {
        assert_eq!(
            commit_reveal::reveal(&env, &user, id, &payload, &salt),
            Err(WillError::CommitmentExpired)
        );
        assert!(
            commit_reveal::get(&env, &user, id).is_none(),
            "expired commitment is deleted"
        );
    });
}

#[test]
fn randomized_order_is_a_permutation() {
    let env = Env::default();
    let (host, ..) = setup(&env);
    env.as_contract(&host, || {
        let mut items = Vec::new(&env);
        for i in 0..20u64 {
            items.push_back(i);
        }
        let shuffled = commit_reveal::randomized_order(&env, items.clone());
        assert_eq!(shuffled.len(), items.len());
        for i in 0..20u64 {
            assert!(shuffled.contains(i));
        }
        assert_ne!(
            shuffled, items,
            "20 items keep their order with negligible probability"
        );
    });
}
