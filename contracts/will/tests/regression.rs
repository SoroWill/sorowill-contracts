//! Regression suite (#888): known bugs and their fixes must stay fixed.
#![allow(dead_code, unused_imports)]
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env,
};
use will::{Allocation, Beneficiary, WillContract, WillContractClient, WillError, WillStatus};

const DAY: u64 = 86_400;

struct Ctx<'a> {
    env: Env,
    client: WillContractClient<'a>,
    contract: Address,
    token: Address,
    owner: Address,
    heir: Address,
}

fn setup<'a>() -> Ctx<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(DAY);
    let owner = Address::generate(&env);
    let heir = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &10_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    Ctx {
        env,
        client,
        contract,
        token,
        owner,
        heir,
    }
}

fn create(c: &Ctx, amount: i128) -> u64 {
    c.client.create_will(
        &c.owner,
        &vec![&c.env, (c.token.clone(), amount)],
        &vec![
            &c.env,
            Beneficiary {
                address: c.heir.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &10,
        &2,
        &vec![&c.env],
        &0,
        &None,
        &0,
    )
}

fn advance(c: &Ctx, secs: u64) {
    let now = c.env.ledger().timestamp();
    c.env.ledger().set_timestamp(now + secs);
}

#[test]
fn regression_terminal_wills_cannot_be_retriggered() {
    let c = setup();
    let id = create(&c, 100);
    c.client.cancel_will(&id, &c.owner);
    advance(&c, 20 * DAY);
    assert!(c.client.try_trigger_will(&id, &None).is_err());
}

#[test]
fn regression_release_pays_exactly_once() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 13 * DAY);
    c.client.trigger_will(&id, &None);
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&id, &None);
    let _ = c.client.try_release_inheritance(&id, &None);
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.heir), 100);
}

#[test]
fn regression_failed_ops_keep_stats_consistent() {
    let c = setup();
    let id = create(&c, 100);
    let stranger = Address::generate(&c.env);
    let _ = c.client.try_cancel_will(&id, &stranger);
    let _ = c.client.try_trigger_will(&id, &None);
    assert!(c.client.audit_protocol_stats().consistent);
    assert!(c.client.health_check().stats_consistent);
}

#[test]
fn regression_cancel_updates_stats() {
    let c = setup();
    let id = create(&c, 100);
    assert_eq!(c.client.get_protocol_stats().active_will_count, 1);
    c.client.cancel_will(&id, &c.owner);
    assert_eq!(c.client.get_protocol_stats().active_will_count, 0);
    assert!(c.client.audit_protocol_stats().consistent);
}

#[test]
fn regression_state_verification_after_lifecycle() {
    let c = setup();
    let a = create(&c, 10);
    let b = create(&c, 20);
    c.client.cancel_will(&a, &c.owner);
    assert!(c.client.verify_will_state(&a).ok);
    assert!(c.client.verify_will_state(&b).ok);
}

#[test]
fn regression_emergency_checkin_restores_active() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    c.client.emergency_checkin(&id, &c.owner);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Active);
}
