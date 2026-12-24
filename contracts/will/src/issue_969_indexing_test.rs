#![cfg(test)]

//! Acceptance tests for the secondary will indexes (#969): index creation,
//! query optimisation, maintenance, and lookups that agree with a full scan.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    contract_indexing::{
        build_index, count_by_status, count_by_token, index_stats, index_will, lookup_by_status,
        lookup_by_token, unindex_will, verify_index, IndexDrift,
    },
    storage, Allocation, Beneficiary, WillContract, WillContractClient, WillStatus,
};

/// Registers the contract and a single shared token, then creates three
/// wills: two for `owner_a` (amounts 100 and 300) and one for `owner_b`
/// (amount 200). Returns the env, contract id, owners and the three will
/// ids in creation order.
fn setup() -> (Env, Address, Address, Address, u64, u64, u64) {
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

    let beneficiary = |env: &Env| {
        vec![
            env,
            Beneficiary {
                address: Address::generate(env),
                allocation: Allocation::Percentage(10_000),
            },
        ]
    };

    let a1 = client.create_will(
        &owner_a,
        &vec![&env, (token.clone(), 100_i128)],
        &beneficiary(&env),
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
        &beneficiary(&env),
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
        &beneficiary(&env),
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    (env, contract_id, token, owner_a, a1, a2, b1)
}

#[test]
fn build_index_covers_every_stored_will() {
    let (env, contract_id, token, _owner, a1, a2, b1) = setup();
    env.as_contract(&contract_id, || {
        let stats = build_index(&env);

        assert_eq!(stats.wills_indexed, 3);
        // All three wills share one token and one status, so both index
        // dimensions collapse to a single populated entry each.
        assert_eq!(stats.token_entries, 1);
        assert_eq!(stats.status_entries, 1);
        assert_eq!(index_stats(&env), stats);

        assert_eq!(count_by_token(&env, &token), 3);
        assert_eq!(count_by_status(&env, &WillStatus::Active), 3);
        assert!(verify_index(&env).is_empty());
        let _ = (a1, a2, b1);
    });
}

#[test]
fn index_lookups_return_bounded_ascending_pages() {
    let (env, contract_id, token, _owner, a1, a2, b1) = setup();
    env.as_contract(&contract_id, || {
        build_index(&env);

        let full = lookup_by_token(&env, &token, &None, 50);
        assert_eq!(full.len(), 3);
        assert_eq!(full.get(0), Some(a1));
        assert_eq!(full.get(1), Some(a2));
        assert_eq!(full.get(2), Some(b1));

        // The cursor is an exclusive id bound, matching the primary
        // indexes' pagination contract.
        let page = lookup_by_token(&env, &token, &Some(a2), 50);
        assert_eq!(page.len(), 1);
        assert_eq!(page.get(0), Some(b1));

        let first = lookup_by_token(&env, &token, &None, 1);
        assert_eq!(first.len(), 1);
        assert_eq!(first.get(0), Some(a1));

        let active = lookup_by_status(&env, &WillStatus::Active, &None, 2);
        assert_eq!(active.len(), 2);
        assert_eq!(active.get(0), Some(a1));

        let cancelled = lookup_by_status(&env, &WillStatus::Cancelled, &None, 50);
        assert!(cancelled.is_empty());
    });
}

#[test]
fn incremental_indexing_and_unindexing_keep_the_index_honest() {
    let (env, contract_id, token, owner_a, a1, a2, b1) = setup();
    let client = WillContractClient::new(&env, &contract_id);

    // Index over a fourth will as well, so the rebuild below exercises a
    // multi-will token entry rather than a single-id one.
    let partial = client.create_will(
        &owner_a,
        &vec![&env, (token.clone(), 50_i128)],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );
    let _ = partial;

    env.as_contract(&contract_id, || {
        let _ = (a1, a2, b1);
        // Build over whatever wills exist right now.
        build_index(&env);
    });

    // Create one more will after the build: it is stored but unindexed.
    let late = client.create_will(
        &owner_a,
        &vec![&env, (token.clone(), 400_i128)],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    env.as_contract(&contract_id, || {
        let drift = verify_index(&env);
        assert!(drift
            .iter()
            .any(|d| d == IndexDrift::MissingFromTokenIndex(late)));
        assert!(drift
            .iter()
            .any(|d| d == IndexDrift::MissingFromStatusIndex(late)));

        // Incremental maintenance: index the late will by hand.
        let will = storage::load_will(&env, late).unwrap();
        index_will(&env, &will);
        assert!(verify_index(&env).is_empty());
        assert_eq!(count_by_token(&env, &token), 5);

        // Removing a will from the indexes is symmetric.
        unindex_will(&env, &will);
        assert!(!lookup_by_token(&env, &token, &None, 50).contains(late));
        let drift = verify_index(&env);
        assert!(drift
            .iter()
            .any(|d| d == IndexDrift::MissingFromStatusIndex(late)));

        // A rebuild repairs the drift the incremental ops left behind.
        build_index(&env);
        assert!(verify_index(&env).is_empty());
    });
}

#[test]
fn status_changes_are_detected_as_drift_and_repaired_by_rebuild() {
    let (env, contract_id, token, owner_a, a1, a2, b1) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let _ = (a2, b1);

    env.as_contract(&contract_id, || {
        build_index(&env);
    });

    // Cancel one will: storage now says Cancelled while the index still
    // holds it under Active.
    client.cancel_will(&a1, &owner_a);

    env.as_contract(&contract_id, || {
        let drift = verify_index(&env);
        assert!(drift
            .iter()
            .any(|d| d == IndexDrift::MissingFromStatusIndex(a1)));
        assert!(drift
            .iter()
            .any(|d| d == IndexDrift::StaleStatusEntry(a1)));

        // Rebuild is idempotent maintenance: status entries are rewritten
        // from storage, so both drift kinds disappear.
        build_index(&env);
        assert!(verify_index(&env).is_empty());

        assert_eq!(count_by_status(&env, &WillStatus::Active), 2);
        let cancelled = lookup_by_status(&env, &WillStatus::Cancelled, &None, 50);
        assert_eq!(cancelled.len(), 1);
        assert_eq!(cancelled.get(0), Some(a1));

        // Cancelling refunded the will's balance, so the token index must
        // no longer carry its id either.
        assert!(!lookup_by_token(&env, &token, &None, 50).contains(a1));
    });
}

#[test]
fn token_index_lookup_agrees_with_a_full_will_scan() {
    let (env, contract_id, token, _owner, _a1, _a2, _b1) = setup();
    env.as_contract(&contract_id, || {
        build_index(&env);

        let indexed = lookup_by_token(&env, &token, &None, 50);

        // Ground truth: walk every allocated id and keep the wills whose
        // balances map holds the token — exactly what the index exists to
        // avoid doing one deserialising read at a time.
        let mut scanned = vec![&env];
        for id in 1..=storage::allocated_will_ids(&env) {
            if let Ok(will) = storage::load_will(&env, id) {
                if will.balances.get(token.clone()).is_some() {
                    scanned.push_back(id);
                }
            }
        }

        assert_eq!(indexed.len(), scanned.len());
        for i in 0..indexed.len() {
            assert_eq!(indexed.get(i), scanned.get(i));
        }
    });
}
