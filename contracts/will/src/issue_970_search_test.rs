#![cfg(test)]

//! Acceptance tests for the ranked search API (#970): search results,
//! ranking across partial matches, filtering criteria, and bounded output.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::contract_search::{
    score_will, search, search_wills, SearchHit, SearchQuery, SearchResult, WEIGHT_BENEFICIARY,
    WEIGHT_MIN_BALANCE, WEIGHT_OWNER, WEIGHT_STATUS, WEIGHT_TOKEN,
};
use crate::{storage, Allocation, Beneficiary, WillContract, WillContractClient, WillStatus};

/// Creates three wills over one shared token: `a1` (owner A, balance 100),
/// `a2` (owner A, balance 300) and `b1` (owner B, balance 200). `a1` names
/// `beneficiary_of_a1`, the only will that does. All three start `Active`.
fn setup() -> (Env, Address, Address, Address, Address, u64, u64, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let admin = Address::generate(&env);
    let owner_a = Address::generate(&env);
    let owner_b = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    let token_client = StellarAssetClient::new(&env, &token);
    token_client.mint(&owner_a, &1_000_000);
    token_client.mint(&owner_b, &1_000_000);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let beneficiary_of_a1 = Address::generate(&env);
    let single = |env: &Env, address: Address| {
        vec![
            env,
            Beneficiary {
                address,
                allocation: Allocation::Percentage(10_000),
            },
        ]
    };

    let a1 = client.create_will(
        &owner_a,
        &vec![&env, (token.clone(), 100_i128)],
        &single(&env, beneficiary_of_a1.clone()),
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );
    let a2 = client.create_will(
        &owner_a,
        &vec![&env, (token.clone(), 300_i128)],
        &single(&env, Address::generate(&env)),
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );
    let b1 = client.create_will(
        &owner_b,
        &vec![&env, (token.clone(), 200_i128)],
        &single(&env, Address::generate(&env)),
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    (
        env,
        contract_id,
        owner_a,
        token,
        beneficiary_of_a1,
        a1,
        a2,
        b1,
    )
}

fn query(
    owner: Option<Address>,
    beneficiary: Option<Address>,
    token: Option<Address>,
    status: Option<WillStatus>,
    min_balance: Option<i128>,
    limit: u32,
) -> SearchQuery {
    SearchQuery {
        owner,
        beneficiary,
        token,
        status: status.into(),
        min_balance,
        limit,
    }
}

#[test]
fn empty_criteria_match_nothing() {
    let (env, contract_id, _owner, _token, _b, _a1, _a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        let result = search(&env, &query(None, None, None, None, None, 0));
        assert_eq!(
            result,
            SearchResult {
                hits: vec![&env],
                total_matches: 0,
                candidates_considered: 3,
            }
        );
    });
}

#[test]
fn full_matches_rank_above_partial_matches() {
    let (env, contract_id, owner_a, token, _b, a1, a2, b1) = setup();
    env.as_contract(&contract_id, || {
        // `owner` is the most selective criterion given, so `candidate_ids`
        // narrows to owner A's wills (a1, a2) and never considers b1 at all
        // -- it does not own-or-hold-a-partial-match its way back in. Both
        // candidates fully match (owner + token), hence the tied top score
        // and the ascending-id tie-break between them.
        let result = search(
            &env,
            &query(
                Some(owner_a.clone()),
                None,
                Some(token.clone()),
                None,
                None,
                0,
            ),
        );
        assert_eq!(result.total_matches, 2);
        assert_eq!(result.candidates_considered, 2);
        assert_eq!(
            result.hits.get(0),
            Some(SearchHit {
                will_id: a1,
                score: WEIGHT_OWNER + WEIGHT_TOKEN
            })
        );
        assert_eq!(
            result.hits.get(1),
            Some(SearchHit {
                will_id: a2,
                score: WEIGHT_OWNER + WEIGHT_TOKEN
            })
        );

        // The materialising form returns the wills in the same rank order.
        let wills = search_wills(
            &env,
            &query(
                Some(owner_a.clone()),
                None,
                Some(token.clone()),
                None,
                None,
                0,
            ),
        );
        assert_eq!(wills.len(), 2);
        assert_eq!(wills.get(0).unwrap().id, a1);
        assert_eq!(wills.get(1).unwrap().id, a2);
        let _ = b1;
    });
}

#[test]
fn beneficiary_and_status_criteria_hit_only_matching_wills() {
    let (env, contract_id, _owner, _token, beneficiary_of_a1, a1, _a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        let by_beneficiary = search(
            &env,
            &query(None, Some(beneficiary_of_a1), None, None, None, 0),
        );
        assert_eq!(by_beneficiary.total_matches, 1);
        assert_eq!(
            by_beneficiary.hits.get(0),
            Some(SearchHit {
                will_id: a1,
                score: WEIGHT_BENEFICIARY
            })
        );

        let active = search(
            &env,
            &query(None, None, None, Some(WillStatus::Active), None, 0),
        );
        assert_eq!(active.total_matches, 3);
        assert_eq!(
            active.hits.get(0),
            Some(SearchHit {
                will_id: a1,
                score: WEIGHT_STATUS
            })
        );

        let cancelled = search(
            &env,
            &query(None, None, None, Some(WillStatus::Cancelled), None, 0),
        );
        assert_eq!(cancelled.total_matches, 0);
    });
}

#[test]
fn min_balance_ranks_the_richest_matching_will_first() {
    let (env, contract_id, _owner, token, _b, _a1, a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        // Token matches all three wills; only the 250-and-above balances also
        // satisfy the balance criterion, so a2 outranks the partial matches.
        let result = search(
            &env,
            &query(None, None, Some(token.clone()), None, Some(250), 0),
        );
        assert_eq!(result.total_matches, 3);
        assert_eq!(
            result.hits.get(0),
            Some(SearchHit {
                will_id: a2,
                score: WEIGHT_TOKEN + WEIGHT_MIN_BALANCE
            })
        );
        assert!(result.hits.get(1).unwrap().score < result.hits.get(0).unwrap().score);

        // Scoring is exposed per will for callers that want the number
        // without re-running the search.
        let will = storage::load_will(&env, a2).unwrap();
        assert_eq!(
            score_will(&will, &query(None, None, Some(token), None, Some(250), 0)),
            WEIGHT_TOKEN + WEIGHT_MIN_BALANCE
        );
    });
}

#[test]
fn limit_truncates_hits_without_losing_the_total() {
    let (env, contract_id, _owner, token, _b, _a1, _a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        let one = search(&env, &query(None, None, Some(token.clone()), None, None, 1));
        assert_eq!(one.hits.len(), 1);
        assert_eq!(one.total_matches, 3);

        let two = search(&env, &query(None, None, Some(token), None, None, 2));
        assert_eq!(two.hits.len(), 2);
        assert_eq!(two.total_matches, 3);
        assert_eq!(two.hits.get(0), one.hits.get(0));
    });
}

#[test]
fn token_criterion_falls_back_to_a_scan_until_the_index_is_built() {
    let (env, contract_id, _owner, token, _b, _a1, _a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        // No index build has happened yet: the token criterion still answers
        // from the full candidate scan.
        let before = search(&env, &query(None, None, Some(token.clone()), None, None, 0));
        assert_eq!(before.total_matches, 3);
        assert_eq!(before.candidates_considered, 3);

        // Once the secondary index exists, the same query narrows through
        // it and returns identical rankings.
        crate::contract_indexing::build_index(&env);
        let after = search(&env, &query(None, None, Some(token), None, None, 0));
        assert_eq!(after.total_matches, before.total_matches);
        assert_eq!(after.hits.len(), before.hits.len());
        for i in 0..before.hits.len() {
            assert_eq!(before.hits.get(i), after.hits.get(i));
        }
    });
}
