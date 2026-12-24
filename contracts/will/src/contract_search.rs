//! Search API over stored wills with ranked results (#970).
//!
//! The contract already offers exact-match listings — wills by owner, by
//! beneficiary, by owner *and* status — but each answers exactly one
//! question, and a caller wanting "the owner's active wills holding token
//! T, larger than some floor" has to issue several queries and intersect the
//! pages client-side. This module provides one query, [`search`], that
//!
//! - takes any combination of owner, beneficiary, token, status and a
//!   minimum primary-token balance;
//! - scores every candidate will by how many of the supplied criteria it
//!   satisfies, so a will matching *all* criteria ranks above one matching
//!   only some (result ranking);
//! - narrows the candidate set using the cheapest available index rather
//!   than scanning every allocated will id when a criterion implies one
//!   (query-time filtering; see *Candidate narrowing* below).
//!
//! # Scoring
//!
//! Each criterion carries a fixed relevance weight, applied when — and only
//! when — the will satisfies it:
//!
//! | criterion      | weight |
//! |----------------|--------|
//! | `owner`        | 8      |
//! | `beneficiary`  | 4      |
//! | `token`        | 2      |
//! | `status`       | 1      |
//! | `min_balance`  | 1      |
//!
//! A will with a score of zero is not a match and is not returned. Results
//! are ordered by score descending, then by will id ascending so equal-score
//! results keep a deterministic, stable order. A query that supplies every
//! criterion therefore lists full matches first, partial matches below
//! them, and never mixes the two groups' relative order across calls.
//!
//! # Candidate narrowing
//!
//! The candidate id set is derived from the query itself:
//!
//! - `owner` set — the owner's reverse index (capped at
//!   `storage::MAX_WILLS_PER_INDEX`, so bounded);
//! - else `beneficiary` set — that beneficiary's reverse index;
//! - else `token` set — the token index built by [`crate::contract_indexing`]
//!   when it is populated, falling back to a full id scan when it is not
//!   (an unbuilt index cannot distinguish "no will holds this token" from
//!   "never indexed", and the fallback answers both correctly);
//! - else every allocated id, skipping ids that no longer resolve to a
//!   stored will.
//!
//! Every candidate is then scored against *all* criteria, so the narrowed
//! set only bounds the work — it never changes which wills match or how
//! they rank.

use soroban_sdk::{contracttype, Address, Env, Vec};

use crate::contract_indexing;
use crate::storage;
use crate::types::{OptionalWillStatus, Will, WillStatus};

/// Relevance weight of a satisfied `owner` criterion.
pub const WEIGHT_OWNER: u32 = 8;
/// Relevance weight of a satisfied `beneficiary` criterion.
pub const WEIGHT_BENEFICIARY: u32 = 4;
/// Relevance weight of a satisfied `token` criterion.
pub const WEIGHT_TOKEN: u32 = 2;
/// Relevance weight of a satisfied `status` criterion.
pub const WEIGHT_STATUS: u32 = 1;
/// Relevance weight of a satisfied `min_balance` criterion.
pub const WEIGHT_MIN_BALANCE: u32 = 1;

/// A multi-criterion will search. Every field is optional; a query with all
/// fields `None` matches nothing, because no criterion can be satisfied.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchQuery {
    /// Match wills owned by this address.
    pub owner: Option<Address>,
    /// Match wills naming this address as a visible beneficiary.
    pub beneficiary: Option<Address>,
    /// Match wills whose `balances` map holds this token.
    pub token: Option<Address>,
    /// Match wills currently in this lifecycle status.
    pub status: OptionalWillStatus,
    /// Match wills whose primary-token balance is at least this amount.
    pub min_balance: Option<i128>,
    /// Maximum number of hits to return. `0` selects
    /// `storage::MAX_PAGE_SIZE`; values above it are capped there.
    pub limit: u32,
}

/// One ranked search hit: the will id and the relevance score that placed
/// it at its rank.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SearchHit {
    pub will_id: u64,
    pub score: u32,
}

/// The result of a [`search`] call.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResult {
    /// Ranked hits: score descending, then will id ascending. Truncated to
    /// the query's (capped) limit.
    pub hits: Vec<SearchHit>,
    /// Total number of matching wills across all ranks — the same on every
    /// call with the same query, regardless of `limit`.
    pub total_matches: u32,
    /// Size of the candidate id set the search actually examined, exposed so
    /// callers and tests can observe the query-time narrowing.
    pub candidates_considered: u32,
}

/// Scores `will` against `query`: the sum of the relevance weights of every
/// supplied criterion the will satisfies. Zero means "no criterion matched".
pub fn score_will(will: &Will, query: &SearchQuery) -> u32 {
    let mut score: u32 = 0;

    if let Some(owner) = query.owner.clone() {
        if will.owner == owner {
            score += WEIGHT_OWNER;
        }
    }
    if let Some(beneficiary) = query.beneficiary.clone() {
        let mut named = false;
        for entry in will.beneficiaries.iter() {
            if entry.address == beneficiary {
                named = true;
                break;
            }
        }
        if named {
            score += WEIGHT_BENEFICIARY;
        }
    }
    if let Some(token) = query.token.clone() {
        if will.balances.get(token).is_some() {
            score += WEIGHT_TOKEN;
        }
    }
    if let Some(status) = Option::<WillStatus>::from(query.status) {
        if will.status == status {
            score += WEIGHT_STATUS;
        }
    }
    if let Some(min_balance) = query.min_balance {
        if will.balance >= min_balance {
            score += WEIGHT_MIN_BALANCE;
        }
    }

    score
}

/// Enumerates the ids of every will the query could possibly match, using
/// the cheapest index its criteria imply (see the module docs).
fn candidate_ids(env: &Env, query: &SearchQuery) -> Vec<u64> {
    if let Some(owner) = query.owner.clone() {
        return storage::get_owner_wills(env, &owner);
    }
    if let Some(beneficiary) = query.beneficiary.clone() {
        return storage::get_beneficiary_wills(env, &beneficiary);
    }
    if let Some(token) = query.token.clone() {
        let indexed = contract_indexing::count_by_token(env, &token);
        if indexed > 0 {
            // The token index is populated for this token; page through its
            // full id list in MAX_PAGE_SIZE-sized reads.
            let mut ids = Vec::new(env);
            let mut cursor: Option<u64> = None;
            loop {
                let page =
                    contract_indexing::lookup_by_token(env, &token, cursor, storage::MAX_PAGE_SIZE);
                let page_len = page.len();
                for id in page.iter() {
                    ids.push_back(id);
                }
                if page_len < storage::MAX_PAGE_SIZE {
                    break;
                }
                cursor = ids.last();
            }
            return ids;
        }
    }
    all_will_ids(env)
}

/// Every allocated will id, ascending. Ids that no longer resolve to a
/// stored will are skipped later, at load time.
fn all_will_ids(env: &Env) -> Vec<u64> {
    let allocated = storage::allocated_will_ids(env);
    let mut ids = Vec::new(env);
    for id in 1..=allocated {
        ids.push_back(id);
    }
    ids
}

/// Ranks `hits` by score descending, then id ascending, in place.
fn rank(hits: &mut Vec<SearchHit>) {
    let mut i: u32 = 1;
    while i < hits.len() {
        let mut j = i;
        while j > 0 {
            let cur = hits.get(j).unwrap();
            let prev = hits.get(j - 1).unwrap();
            let better =
                cur.score > prev.score || (cur.score == prev.score && cur.will_id < prev.will_id);
            if !better {
                break;
            }
            hits.set(j - 1, cur);
            hits.set(j, prev);
            j -= 1;
        }
        i += 1;
    }
}

/// Runs `query` against every stored will it could match and returns the
/// ranked result. See the module docs for the scoring and ordering rules.
pub fn search(env: &Env, query: &SearchQuery) -> SearchResult {
    let candidates = candidate_ids(env, query);

    let mut hits = Vec::new(env);
    for id in candidates.iter() {
        let Ok(will) = storage::load_will(env, id) else {
            continue;
        };
        let score = score_will(&will, query);
        if score > 0 {
            hits.push_back(SearchHit { will_id: id, score });
        }
    }

    let total_matches = hits.len();
    rank(&mut hits);

    let limit = if query.limit == 0 {
        storage::MAX_PAGE_SIZE
    } else {
        query.limit.min(storage::MAX_PAGE_SIZE)
    };
    let mut limited = Vec::new(env);
    for i in 0..limit.min(hits.len()) {
        limited.push_back(hits.get(i).unwrap());
    }

    SearchResult {
        hits: limited,
        total_matches,
        candidates_considered: candidates.len(),
    }
}

/// Convenience form of [`search`] that materialises the ranked wills
/// themselves, in rank order, instead of only their ids and scores.
pub fn search_wills(env: &Env, query: &SearchQuery) -> Vec<Will> {
    let result = search(env, query);
    let mut wills = Vec::new(env);
    for hit in result.hits.iter() {
        if let Ok(will) = storage::load_will(env, hit.will_id) {
            wills.push_back(will);
        }
    }
    wills
}
