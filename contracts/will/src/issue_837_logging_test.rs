#![cfg(test)]

//! Audit logging regression coverage for issue #837.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    ActionLogScope, Allocation, Beneficiary, EmergencyAction, WillContract, WillContractClient,
};

const DAY: u64 = 86_400;

#[test]
fn queryable_action_log_preserves_sequence_time_action_and_actor() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &100_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let beneficiary = Beneficiary {
        address: Address::generate(&env),
        allocation: Allocation::Percentage(10_000),
    };
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 100_000)],
        &vec![&env, beneficiary],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    // The log starts empty: creation does not record an emergency action.
    let scope = ActionLogScope::Will(will_id);
    assert!(client.get_emergency_actions(&scope, &None, &50).is_empty());

    // Miss the check-in deadline, trigger, then have the owner recover via
    // `emergency_checkin`, which is what actually appends an `OwnerCheckIn`
    // entry to the log.
    env.ledger().with_mut(|l| l.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|l| l.timestamp += 1);
    client.emergency_checkin(&will_id, &owner);

    let page = client.get_emergency_actions(&scope, &None, &50);
    assert_eq!(page.len(), 1);
    let first = page.get(0).unwrap();
    assert_eq!(first.sequence, 1);
    assert_eq!(first.timestamp, 1_700_000_000 + 91 * DAY + 1);
    assert_eq!(first.action, EmergencyAction::OwnerCheckIn);
    assert_eq!(first.actor, Some(owner));
    assert!(client
        .get_emergency_actions(&scope, &Some(1), &50)
        .is_empty());
}
