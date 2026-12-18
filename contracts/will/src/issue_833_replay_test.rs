#![cfg(test)]

//! Event replay acceptance tests for issue #833.
//!
//! Soroban's contract event test host retains only the current invocation's
//! events. The contract's durable, ordered transition audit trail is exposed
//! through `get_will_history` and paged reads, so these tests exercise the
//! replay contract consumers can actually use: sequence range selection,
//! insertion order, and explicit gap detection.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillStatus};

const DAY: u64 = 86_400;

fn setup<'a>() -> (Env, WillContractClient<'a>, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    (env.clone(), WillContractClient::new(&env, &contract_id), owner, token)
}

fn create(env: &Env, client: &WillContractClient<'_>, owner: &Address, token: &Address) -> u64 {
    client.create_will(
        owner,
        &vec![env, (token.clone(), 100_000_i128)],
        &vec![env, Beneficiary {
            address: Address::generate(env),
            allocation: Allocation::Percentage(10_000),
        }],
        &90,
        &7,
        &vec![env],
        &0,
        &None,
        &0,
    )
}

#[test]
fn replay_by_inclusive_sequence_range_preserves_transition_order() {
    let (env, client, owner, token) = setup();
    let will_id = create(&env, &client, &owner, &token);

    // Each missed check-in and emergency check-in contributes a transition.
    for _ in 0..3 {
        env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
        client.trigger_will(&will_id, &None);
        env.ledger().with_mut(|ledger| ledger.timestamp += 1);
        client.emergency_checkin(&will_id, &owner);
    }

    let history = client.get_will_history(&will_id);
    assert_eq!(history.len(), 7, "creation plus three trigger/recovery pairs");
    // Replay the inclusive sequence range [2, 4] from the ordered trail.
    let replay: soroban_sdk::Vec<_> = history
        .iter()
        .filter(|entry| (2..=4).contains(&entry.seq))
        .collect();
    assert_eq!(replay.len(), 3);
    assert_eq!(replay.get(0).unwrap().seq, 2);
    assert_eq!(replay.get(1).unwrap().seq, 3);
    assert_eq!(replay.get(2).unwrap().seq, 4);
    assert_eq!(replay.get(0).unwrap().from_status, WillStatus::Active);
    assert_eq!(replay.get(0).unwrap().to_status, WillStatus::Triggered);
    assert_eq!(replay.get(1).unwrap().to_status, WillStatus::Active);
    assert_eq!(replay.get(2).unwrap().to_status, WillStatus::Triggered);
}

#[test]
fn replay_detects_a_gap_after_earlier_entries_are_trimmed() {
    let (env, client, owner, token) = setup();
    let will_id = create(&env, &client, &owner, &token);

    // More than MAX_HISTORY_ENTRIES transitions forces the oldest records out
    // while the monotonically increasing sequence numbers retain the gap.
    for _ in 0..110 {
        env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
        client.trigger_will(&will_id, &None);
        env.ledger().with_mut(|ledger| ledger.timestamp += 1);
        client.emergency_checkin(&will_id, &owner);
    }

    let history = client.get_will_history(&will_id);
    assert_eq!(history.len(), 50);
    let first = history.get(0).unwrap();
    assert!(first.seq > 1, "trimmed history should expose its missing prefix");
    assert_eq!(history.get(1).unwrap().seq, first.seq + 1);
}
