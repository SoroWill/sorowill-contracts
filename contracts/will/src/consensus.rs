//! Multi-party consensus for will operations (#864).
//!
//! A proposal names an action (a `Symbol` plus a 32-byte hash of its
//! arguments), a fixed voter set and a quorum. Each voter may vote once,
//! yes or no. The proposal:
//!
//! - **passes** as soon as the yes votes reach the quorum;
//! - is **rejected** as soon as the quorum can no longer be reached
//!   (`no > voters - quorum`);
//! - **expires** once its deadline passes while still open.
//!
//! A closed proposal accepts no more votes. The caller executes the action
//! after checking [`is_passed`] for the hash it is about to apply, so a vote
//! cannot be replayed against different arguments.

use soroban_sdk::{contracttype, Address, BytesN, Env, Map, Symbol, Vec};

use crate::errors::WillError;

/// Maximum voters per proposal; keeps the stored vote map bounded.
pub const MAX_VOTERS: u32 = 20;

#[contracttype]
#[derive(Clone)]
enum ConsensusKey {
    /// `(will_id)` -> last proposal id handed out.
    NextId(u64),
    /// `(will_id, proposal_id)` -> the proposal.
    Proposal(u64, u32),
}

#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ProposalStatus {
    Open,
    Passed,
    Rejected,
    Expired,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proposal {
    pub id: u32,
    pub will_id: u64,
    pub proposer: Address,
    /// What is being agreed, for example `symbol_short!("upd_bens")`.
    pub action: Symbol,
    /// Hash of the action's arguments; execution must present the same hash.
    pub payload_hash: BytesN<32>,
    pub voters: Vec<Address>,
    pub quorum: u32,
    /// Votes cast so far: voter -> approve.
    pub votes: Map<Address, bool>,
    pub yes: u32,
    pub no: u32,
    pub created_at: u64,
    pub expires_at: u64,
    pub status: ProposalStatus,
}

/// Vote counts and status, as returned by [`tally`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tally {
    pub yes: u32,
    pub no: u32,
    pub outstanding: u32,
    pub quorum: u32,
    pub status: ProposalStatus,
}

fn store(env: &Env, proposal: &Proposal) {
    env.storage().persistent().set(
        &ConsensusKey::Proposal(proposal.will_id, proposal.id),
        proposal,
    );
}

/// Status after applying the deadline to an open proposal.
fn effective_status(env: &Env, proposal: &Proposal) -> ProposalStatus {
    if proposal.status == ProposalStatus::Open && env.ledger().timestamp() >= proposal.expires_at {
        ProposalStatus::Expired
    } else {
        proposal.status
    }
}

/// Opens a proposal and returns its id. `proposer` must authorize.
///
/// # Errors
/// [`WillError::InvalidQuorum`] if `voters` is empty, longer than
/// [`MAX_VOTERS`] or has duplicates, or `quorum` is 0 or above `voters.len()`.
#[allow(clippy::too_many_arguments)]
pub fn propose(
    env: &Env,
    will_id: u64,
    proposer: &Address,
    action: Symbol,
    payload_hash: BytesN<32>,
    voters: Vec<Address>,
    quorum: u32,
    ttl_seconds: u64,
) -> Result<u32, WillError> {
    proposer.require_auth();
    let count = voters.len();
    if count == 0 || count > MAX_VOTERS || quorum == 0 || quorum > count {
        return Err(WillError::InvalidQuorum);
    }
    for (i, voter) in voters.iter().enumerate() {
        if voters.first_index_of(&voter) != Some(i as u32) {
            return Err(WillError::InvalidQuorum);
        }
    }

    let next_key = ConsensusKey::NextId(will_id);
    let id = env
        .storage()
        .persistent()
        .get::<_, u32>(&next_key)
        .unwrap_or(0)
        .saturating_add(1);
    env.storage().persistent().set(&next_key, &id);

    let now = env.ledger().timestamp();
    store(
        env,
        &Proposal {
            id,
            will_id,
            proposer: proposer.clone(),
            action,
            payload_hash,
            voters,
            quorum,
            votes: Map::new(env),
            yes: 0,
            no: 0,
            created_at: now,
            expires_at: now.saturating_add(ttl_seconds),
            status: ProposalStatus::Open,
        },
    );
    Ok(id)
}

/// Records `voter`'s vote and returns the proposal's status afterwards.
///
/// # Errors
/// - [`WillError::ProposalNotFound`] for an unknown id.
/// - [`WillError::ProposalClosed`] if it already passed, was rejected or
///   has expired.
/// - [`WillError::NotAVoter`] if `voter` is not in the voter set.
/// - [`WillError::AlreadyVoted`] on a second vote by the same voter.
pub fn vote(
    env: &Env,
    will_id: u64,
    proposal_id: u32,
    voter: &Address,
    approve: bool,
) -> Result<ProposalStatus, WillError> {
    voter.require_auth();
    let mut proposal = get(env, will_id, proposal_id).ok_or(WillError::ProposalNotFound)?;
    let status = effective_status(env, &proposal);
    if status != ProposalStatus::Open {
        if status != proposal.status {
            proposal.status = status;
            store(env, &proposal);
        }
        return Err(WillError::ProposalClosed);
    }
    if !proposal.voters.contains(voter) {
        return Err(WillError::NotAVoter);
    }
    if proposal.votes.contains_key(voter.clone()) {
        return Err(WillError::AlreadyVoted);
    }

    proposal.votes.set(voter.clone(), approve);
    if approve {
        proposal.yes += 1;
    } else {
        proposal.no += 1;
    }
    let voters = proposal.voters.len();
    if proposal.yes >= proposal.quorum {
        proposal.status = ProposalStatus::Passed;
    } else if proposal.no > voters - proposal.quorum {
        proposal.status = ProposalStatus::Rejected;
    }
    store(env, &proposal);
    Ok(proposal.status)
}

/// The stored proposal, if any.
pub fn get(env: &Env, will_id: u64, proposal_id: u32) -> Option<Proposal> {
    env.storage()
        .persistent()
        .get(&ConsensusKey::Proposal(will_id, proposal_id))
}

/// Current counts, with the deadline applied to the status.
pub fn tally(env: &Env, will_id: u64, proposal_id: u32) -> Result<Tally, WillError> {
    let proposal = get(env, will_id, proposal_id).ok_or(WillError::ProposalNotFound)?;
    Ok(Tally {
        yes: proposal.yes,
        no: proposal.no,
        outstanding: proposal.voters.len() - proposal.yes - proposal.no,
        quorum: proposal.quorum,
        status: effective_status(env, &proposal),
    })
}

/// Whether the proposal passed for exactly this action and payload.
pub fn is_passed(
    env: &Env,
    will_id: u64,
    proposal_id: u32,
    action: &Symbol,
    payload_hash: &BytesN<32>,
) -> bool {
    get(env, will_id, proposal_id).is_some_and(|p| {
        p.status == ProposalStatus::Passed && &p.action == action && &p.payload_hash == payload_hash
    })
}
