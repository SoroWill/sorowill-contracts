#![cfg(test)]
//! Tests for multi-party consensus (#864).

use soroban_sdk::{
    contract, contractimpl, symbol_short,
    testutils::{Address as _, Ledger},
    vec, Address, BytesN, Env, Vec,
};

use crate::consensus::{self, ProposalStatus, MAX_VOTERS};
use crate::errors::WillError;

#[contract]
struct ConsensusHost;

#[contractimpl]
impl ConsensusHost {}

const DAY: u64 = 86_400;

fn setup(env: &Env, voters: u32) -> (Address, Vec<Address>) {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let mut list = Vec::new(env);
    for _ in 0..voters {
        list.push_back(Address::generate(env));
    }
    (env.register(ConsensusHost, ()), list)
}

/// Runs `f` as a fresh top-level invocation of the host, as a real
/// entrypoint call would be (so each `require_auth` is its own frame).
fn at<T>(env: &Env, host: &Address, f: impl FnOnce(&Env) -> T) -> T {
    env.as_contract(host, || f(env))
}

fn hash(env: &Env, byte: u8) -> BytesN<32> {
    BytesN::from_array(env, &[byte; 32])
}

#[test]
fn proposal_passes_when_yes_votes_reach_quorum() {
    let env = Env::default();
    let (host, voters) = setup(&env, 3);
    {
        let id = at(&env, &host, |env| {
            consensus::propose(
                env,
                1,
                &voters.get(0).unwrap(),
                symbol_short!("upd"),
                hash(env, 1),
                voters.clone(),
                2,
                DAY,
            )
        })
        .unwrap();
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(0).unwrap(),
                true
            )),
            Ok(ProposalStatus::Open)
        );
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(1).unwrap(),
                true
            )),
            Ok(ProposalStatus::Passed)
        );

        let tally = at(&env, &host, |env| consensus::tally(env, 1, id)).unwrap();
        assert_eq!(
            (tally.yes, tally.no, tally.outstanding, tally.quorum),
            (2, 0, 1, 2)
        );
        assert!(at(&env, &host, |env| consensus::is_passed(
            env,
            1,
            id,
            &symbol_short!("upd"),
            &hash(env, 1)
        )));
        // A different payload or action is not covered by the vote.
        assert!(!at(&env, &host, |env| consensus::is_passed(
            env,
            1,
            id,
            &symbol_short!("upd"),
            &hash(env, 2)
        )));
        assert!(!at(&env, &host, |env| consensus::is_passed(
            env,
            1,
            id,
            &symbol_short!("other"),
            &hash(env, 1)
        )));
        // Closed proposals take no more votes.
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(2).unwrap(),
                true
            )),
            Err(WillError::ProposalClosed)
        );
    }
}

#[test]
fn proposal_is_rejected_once_quorum_is_unreachable() {
    let env = Env::default();
    let (host, voters) = setup(&env, 3);
    {
        let id = at(&env, &host, |env| {
            consensus::propose(
                env,
                1,
                &voters.get(0).unwrap(),
                symbol_short!("upd"),
                hash(env, 1),
                voters.clone(),
                2,
                DAY,
            )
        })
        .unwrap();
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(0).unwrap(),
                false
            )),
            Ok(ProposalStatus::Open)
        );
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(1).unwrap(),
                false
            )),
            Ok(ProposalStatus::Rejected)
        );
        assert!(!at(&env, &host, |env| consensus::is_passed(
            env,
            1,
            id,
            &symbol_short!("upd"),
            &hash(env, 1)
        )));
    }
}

#[test]
fn votes_are_validated() {
    let env = Env::default();
    let (host, voters) = setup(&env, 3);
    {
        let id = at(&env, &host, |env| {
            consensus::propose(
                env,
                1,
                &voters.get(0).unwrap(),
                symbol_short!("upd"),
                hash(env, 1),
                voters.clone(),
                3,
                DAY,
            )
        })
        .unwrap();
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &Address::generate(env),
                true
            )),
            Err(WillError::NotAVoter)
        );
        at(&env, &host, |env| {
            consensus::vote(env, 1, id, &voters.get(0).unwrap(), true)
        })
        .unwrap();
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                id,
                &voters.get(0).unwrap(),
                false
            )),
            Err(WillError::AlreadyVoted)
        );
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                99,
                &voters.get(0).unwrap(),
                true
            )),
            Err(WillError::ProposalNotFound)
        );
        // Proposals are scoped per will.
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                2,
                id,
                &voters.get(1).unwrap(),
                true
            )),
            Err(WillError::ProposalNotFound)
        );
    }
}

#[test]
fn open_proposal_expires_at_its_deadline() {
    let env = Env::default();
    let (host, voters) = setup(&env, 2);
    {
        let id = at(&env, &host, |env| {
            consensus::propose(
                env,
                1,
                &voters.get(0).unwrap(),
                symbol_short!("upd"),
                hash(env, 1),
                voters.clone(),
                2,
                DAY,
            )
        })
        .unwrap();
        assert_eq!(id, 1);
        at(&env, &host, |env| {
            consensus::vote(env, 1, id, &voters.get(0).unwrap(), true)
        })
        .unwrap();
    }
    env.ledger().with_mut(|l| l.timestamp += DAY);
    {
        assert_eq!(
            at(&env, &host, |env| consensus::tally(env, 1, 1))
                .unwrap()
                .status,
            ProposalStatus::Expired
        );
        assert_eq!(
            at(&env, &host, |env| consensus::vote(
                env,
                1,
                1,
                &voters.get(1).unwrap(),
                true
            )),
            Err(WillError::ProposalClosed)
        );
        assert_eq!(
            at(&env, &host, |env| consensus::get(env, 1, 1))
                .unwrap()
                .status,
            ProposalStatus::Expired
        );
    }
}

#[test]
fn quorum_and_voter_set_are_validated() {
    let env = Env::default();
    let (host, voters) = setup(&env, 3);
    {
        let p = voters.get(0).unwrap();
        let propose = |voters: Vec<Address>, quorum: u32| {
            at(&env, &host, |env| {
                consensus::propose(
                    env,
                    1,
                    &p,
                    symbol_short!("upd"),
                    hash(env, 1),
                    voters,
                    quorum,
                    DAY,
                )
            })
        };
        assert_eq!(propose(voters.clone(), 0), Err(WillError::InvalidQuorum));
        assert_eq!(propose(voters.clone(), 4), Err(WillError::InvalidQuorum));
        assert_eq!(propose(Vec::new(&env), 1), Err(WillError::InvalidQuorum));
        let dup = vec![&env, p.clone(), p.clone()];
        assert_eq!(propose(dup, 1), Err(WillError::InvalidQuorum));
        let mut too_many = Vec::new(&env);
        for _ in 0..=MAX_VOTERS {
            too_many.push_back(Address::generate(&env));
        }
        assert_eq!(propose(too_many, 1), Err(WillError::InvalidQuorum));
        // Ids increase per will.
        assert_eq!(propose(voters.clone(), 1), Ok(1));
        assert_eq!(propose(voters.clone(), 1), Ok(2));
    }
}
