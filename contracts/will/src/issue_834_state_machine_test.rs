#![cfg(test)]

//! State-machine acceptance tests for issue #834. These tests exercise the
//! lifecycle paths and rejected edges represented by the contract state graph.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError, WillStatus};

const DAY: u64 = 86_400;

fn setup<'a>() -> (Env, WillContractClient<'a>, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    (
        env.clone(),
        WillContractClient::new(&env, &contract_id),
        owner,
        token,
    )
}

fn create(
    env: &Env,
    client: &WillContractClient<'_>,
    owner: &Address,
    token: &Address,
    confirmation_window: u64,
    grace_days: u64,
) -> u64 {
    client.create_will(
        owner,
        &vec![env, (token.clone(), 100_000_i128)],
        &vec![
            env,
            Beneficiary {
                address: Address::generate(env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &grace_days,
        &vec![env],
        &0,
        &None,
        &confirmation_window,
    )
}

#[test]
fn pending_confirmation_edges_confirm_and_cancel() {
    let (env, client, owner, token) = setup();
    let confirmed = create(&env, &client, &owner, &token, 30 * DAY, 7);
    assert_eq!(
        client.get_will(&confirmed).status,
        WillStatus::PendingConfirmation
    );
    client.confirm_will(&confirmed, &owner);
    assert_eq!(client.get_will(&confirmed).status, WillStatus::Active);

    let cancelled = create(&env, &client, &owner, &token, 30 * DAY, 7);
    client.cancel_will(&cancelled, &owner);
    assert_eq!(client.get_will(&cancelled).status, WillStatus::Cancelled);
}

#[test]
fn active_triggered_recovery_release_and_settlement_edges() {
    let (env, client, owner, token) = setup();
    let will_id = create(&env, &client, &owner, &token, 0, 1);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Active);

    env.ledger().with_mut(|ledger| ledger.timestamp += 90 * DAY);
    client.trigger_will(&will_id, &None);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Triggered);

    // First will uses the owner recovery edge Triggered -> Active.
    env.ledger().with_mut(|ledger| ledger.timestamp += 1);
    client.emergency_checkin(&will_id, &owner);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Active);

    // Trigger again, then let the grace window elapse and complete the
    // Triggered -> Released -> Settled path.
    env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|ledger| ledger.timestamp += 2 * DAY);
    client.release_inheritance(&will_id, &None);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Released);
    client.close_will(&will_id, &owner);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Settled);
}

#[test]
fn invalid_lifecycle_edges_return_typed_errors() {
    let (env, client, owner, token) = setup();
    let will_id = create(&env, &client, &owner, &token, 0, 7);

    assert_eq!(
        client.try_confirm_will(&will_id, &owner),
        Err(Ok(WillError::WillNotConfirmed.into()))
    );
    assert_eq!(
        client.try_release_inheritance(&will_id, &None),
        Err(Ok(WillError::WillNotTriggered.into()))
    );
    assert_eq!(
        client.try_close_will(&will_id, &owner),
        Err(Ok(WillError::WillNotReleased.into()))
    );
    assert_eq!(client.get_will(&will_id).status, WillStatus::Active);
}
