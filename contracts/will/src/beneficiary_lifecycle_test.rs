#![cfg(test)]

//! Regression test proving `update_beneficiaries` is not a cached/stale
//! write: a beneficiary-list change made via `update_beneficiaries` must be
//! exactly what `release_inheritance` pays out later, after the will goes
//! through `trigger_will` and the full grace period — not whatever list was
//! present at `create_will` time.
//!
//! Self-contained module (its own `setup`) so it does not depend on the
//! large pre-existing `test.rs` suite, which still constructs `Beneficiary`
//! via the old `basis_points` field.
//!
//! # Beneficiary-order immutability guarantee (issue #657)
//!
//! The beneficiary list (addresses *and* their order) is snapshotted at
//! `trigger_will` time. Once a will is `Triggered`, `update_beneficiaries`
//! is rejected, so `release_inheritance` always pays exactly the list that
//! was current when the will was triggered — even if the owner reorders or
//! replaces beneficiaries between trigger and release. The snapshot is only
//! discarded if the will returns to `Active` (e.g. via `emergency_checkin`),
//! in which case the next `trigger_will` captures the then-current list.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::fuzz_harness::{
    assert_beneficiaries_are_indexed, assert_removed_beneficiaries_are_unindexed,
};
use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError, WillStatus};

const DAY: u64 = 86_400;

#[test]
fn release_pays_the_updated_beneficiary_list_not_the_original_one() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_address = sac.address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &token_address);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let original = Address::generate(&env);
    let replacement_a = Address::generate(&env);
    let replacement_b = Address::generate(&env);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: original.clone(),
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

    // The owner changes their mind well before ever missing a check-in.
    client.update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: replacement_a.clone(),
                allocation: Allocation::Percentage(6_000),
            },
            Beneficiary {
                address: replacement_b.clone(),
                allocation: Allocation::Percentage(4_000),
            },
        ],
    );

    // Sanity check: the update is visible via get_will before anything else
    // happens.
    let updated = client.get_will(&will_id);
    assert_eq!(updated.beneficiaries.len(), 2);

    // The same reverse-index invariants the fuzz harness checks after every
    // accepted update_beneficiaries (issue #267): the new beneficiaries are
    // reachable, and the replaced one is not left with a stale index entry.
    assert_beneficiaries_are_indexed(&client, &updated);
    assert_removed_beneficiaries_are_unindexed(&client, will_id, std::slice::from_ref(&original));

    // Full lifecycle: missed check-in -> trigger -> grace period -> release.
    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|l| l.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);

    assert_eq!(
        token.balance(&original),
        0,
        "the original (renounced/replaced) beneficiary must not be paid"
    );
    assert_eq!(token.balance(&replacement_a), 600_000);
    assert_eq!(token.balance(&replacement_b), 400_000);
    assert_eq!(token.balance(&client.address), 0);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Released);
}

/// The same property, but the beneficiary list is changed a second time
/// *after* the will has already been triggered (still inside the grace
/// period) — `guardian_trigger`-free early-release paths and cancellation
/// aside, an owner is allowed to keep adjusting beneficiaries up until
/// release actually happens, and the final list must win.
#[test]
fn release_pays_the_latest_of_several_beneficiary_updates() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_address = sac.address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &token_address);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let first = Address::generate(&env);
    let second = Address::generate(&env);
    let third = Address::generate(&env);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: first.clone(),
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

    client.update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: second.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
    );
    assert_beneficiaries_are_indexed(&client, &client.get_will(&will_id));
    assert_removed_beneficiaries_are_unindexed(&client, will_id, std::slice::from_ref(&first));

    client.update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: third.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
    );
    assert_beneficiaries_are_indexed(&client, &client.get_will(&will_id));
    assert_removed_beneficiaries_are_unindexed(&client, will_id, &[first.clone(), second.clone()]);

    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|l| l.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);

    assert_eq!(token.balance(&first), 0);
    assert_eq!(token.balance(&second), 0);
    assert_eq!(token.balance(&third), 1_000_000);
}

/// Verify that attempting to update beneficiaries after the will is triggered
/// (i.e., when in Triggered status) is rejected, as beneficiaries can only be
/// modified while the will is Active.
#[test]
fn update_beneficiaries_rejected_after_trigger() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_address = sac.address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);
    let _token = TokenClient::new(&env, &token_address);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let original = Address::generate(&env);
    let new_beneficiary = Address::generate(&env);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: original.clone(),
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

    // Advance past check-in deadline and trigger the will
    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);

    // The will is now Triggered; attempting to update beneficiaries should fail
    let result = client.try_update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: new_beneficiary.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
    );

    // Issue #732: the rejection is a specific, documented error, and the
    // stored list is left untouched.
    assert_eq!(
        result,
        Err(Ok(WillError::WillNotActive.into())),
        "update_beneficiaries must be rejected with WillNotActive after trigger"
    );
    assert_eq!(
        client
            .get_will(&will_id)
            .beneficiaries
            .get(0)
            .unwrap()
            .address,
        original,
        "a rejected update must not change the stored beneficiary list"
    );
}

/// Issue #657: the beneficiary list (addresses and order) is snapshotted at
/// trigger time. A reorder/replacement attempted between trigger and release
/// must not affect payouts: `release_inheritance` pays exactly the
/// trigger-time snapshot.
#[test]
fn release_pays_trigger_time_snapshot_despite_reorder_attempt() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_address = sac.address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &token_address);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    // Trigger-time list: alice 60%, bob 40% (in that order).
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: alice.clone(),
                allocation: Allocation::Percentage(6_000),
            },
            Beneficiary {
                address: bob.clone(),
                allocation: Allocation::Percentage(4_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    // Snapshot the trigger-time list for later comparison.
    let snapshot = client.get_will(&will_id).beneficiaries.clone();
    assert_eq!(snapshot.len(), 2);

    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);

    // Within the grace period, attempt to reorder/replace the list. This must
    // be rejected because the will is no longer Active.
    let reorder_result = client.try_update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: bob.clone(),
                allocation: Allocation::Percentage(4_000),
            },
            Beneficiary {
                address: alice.clone(),
                allocation: Allocation::Percentage(6_000),
            },
        ],
    );
    assert!(
        reorder_result.is_err(),
        "reordering beneficiaries after trigger must be rejected"
    );

    let replace_result = client.try_update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: carol.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
    );
    assert!(
        replace_result.is_err(),
        "replacing beneficiaries after trigger must be rejected"
    );

    // The stored list is still exactly the trigger-time snapshot.
    let after_attempts = client.get_will(&will_id).beneficiaries.clone();
    assert_eq!(after_attempts.len(), snapshot.len());
    for i in 0..snapshot.len() {
        assert_eq!(after_attempts.get(i).unwrap(), snapshot.get(i).unwrap());
    }

    // Release pays exactly the trigger-time snapshot.
    env.ledger().with_mut(|l| l.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);

    assert_eq!(token.balance(&alice), 600_000);
    assert_eq!(token.balance(&bob), 400_000);
    assert_eq!(token.balance(&carol), 0);
    assert_eq!(token.balance(&client.address), 0);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Released);
}

/// Issue #657: after `emergency_checkin` returns the will to Active, a new
/// `trigger_will` must capture the then-current beneficiary list (the old
/// snapshot is discarded).
#[test]
fn retrigger_after_emergency_checkin_captures_current_list() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(owner.clone());
    let token_address = sac.address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &token_address);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: alice.clone(),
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

    // First trigger captures [alice].
    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);

    // Owner checks in, returning the will to Active.
    client.emergency_checkin(&will_id, &owner);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Active);

    // Owner changes the list while Active again.
    client.update_beneficiaries(
        &will_id,
        &owner,
        &vec![
            &env,
            Beneficiary {
                address: bob.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
    );

    // Second trigger must capture the then-current list ([bob]).
    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|l| l.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);

    assert_eq!(token.balance(&alice), 0);
    assert_eq!(token.balance(&bob), 1_000_000);
    assert_eq!(token.balance(&client.address), 0);
}
