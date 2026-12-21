#![cfg(test)]

//! Tests for issue #918: lifecycle state machine (`will_state_machine`).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::will_state_machine::{can_transition, is_terminal};
use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillStatus};

const ALL: [WillStatus; 6] = [
    WillStatus::PendingConfirmation,
    WillStatus::Active,
    WillStatus::Triggered,
    WillStatus::Released,
    WillStatus::Cancelled,
    WillStatus::Settled,
];

/// Creates a will; `delay` > 0 leaves it in `PendingConfirmation`.
pub(crate) fn setup(delay: u64) -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &soroban_sdk::Vec::new(&env),
        &0,
        &None,
        &delay,
    );
    (env, contract_id, owner, will_id)
}

#[test]
fn state_machine_table_has_exactly_eight_edges() {
    let mut n = 0;
    for a in ALL.iter() {
        for b in ALL.iter() {
            if can_transition(*a, *b) {
                n += 1;
            }
        }
    }
    assert_eq!(n, 8);
}

#[test]
fn state_machine_no_self_transitions() {
    for s in ALL.iter() {
        assert!(!can_transition(*s, *s));
    }
}

#[test]
fn state_machine_terminal_states_have_no_exits() {
    for s in [WillStatus::Cancelled, WillStatus::Settled] {
        assert!(is_terminal(s));
        for t in ALL.iter() {
            assert!(!can_transition(s, *t));
        }
    }
    assert!(!is_terminal(WillStatus::Active));
}

#[test]
fn state_machine_view_matches_table_for_every_pair() {
    let (env, id, _owner, _will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    for a in ALL.iter() {
        let next = client.mk_next_states(a);
        for b in ALL.iter() {
            assert_eq!(client.mk_can_transition(a, b), can_transition(*a, *b));
            assert_eq!(next.contains(b), can_transition(*a, *b));
        }
    }
}

#[test]
fn state_machine_owner_confirms_pending_will() {
    let (env, id, owner, will_id) = setup(3_600);
    let client = WillContractClient::new(&env, &id);
    assert_eq!(
        client.get_will_status(&will_id),
        WillStatus::PendingConfirmation
    );
    client.mk_checked_transition(&will_id, &owner, &WillStatus::Active);
    assert_eq!(client.get_will_status(&will_id), WillStatus::Active);
}

#[test]
fn state_machine_illegal_transition_is_rejected() {
    let (env, id, owner, will_id) = setup(3_600);
    let client = WillContractClient::new(&env, &id);
    assert!(client
        .try_mk_checked_transition(&will_id, &owner, &WillStatus::Settled)
        .is_err());
}

#[test]
fn state_machine_fund_moving_transition_is_not_direct() {
    let (env, id, owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    // Active -> Cancelled is legal in the table but must use cancel_will.
    assert!(client
        .try_mk_checked_transition(&will_id, &owner, &WillStatus::Cancelled)
        .is_err());
    assert_eq!(client.get_will_status(&will_id), WillStatus::Active);
}

#[test]
fn state_machine_non_owner_is_rejected() {
    let (env, id, _owner, will_id) = setup(3_600);
    let client = WillContractClient::new(&env, &id);
    let other = Address::generate(&env);
    assert!(client
        .try_mk_checked_transition(&will_id, &other, &WillStatus::Active)
        .is_err());
}
