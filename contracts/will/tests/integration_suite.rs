//! Integration suite (#887): full flows, multi-contract and error scenarios.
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
fn full_flow_create_checkin_trigger_release() {
    let c = setup();
    let id = create(&c, 1_000);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Active);
    advance(&c, 5 * DAY);
    c.client.check_in(&id, &c.owner);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Triggered);
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&id, &None);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Released);
    let t = TokenClient::new(&c.env, &c.token);
    assert_eq!(t.balance(&c.heir), 1_000);
    assert_eq!(t.balance(&c.contract), 0);
}

#[test]
fn full_flow_cancel_refunds_owner() {
    let c = setup();
    let id = create(&c, 500);
    let t = TokenClient::new(&c.env, &c.token);
    assert_eq!(t.balance(&c.owner), 9_500);
    c.client.cancel_will(&id, &c.owner);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Cancelled);
    assert_eq!(t.balance(&c.owner), 10_000);
}

#[test]
fn multi_contract_instances_are_isolated() {
    let c = setup();
    let other = c.env.register(WillContract, ());
    let other_client = WillContractClient::new(&c.env, &other);
    let a = create(&c, 100);
    let b = other_client.create_will(
        &c.owner,
        &vec![&c.env, (c.token.clone(), 200_i128)],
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
    );
    c.client.cancel_will(&a, &c.owner);
    assert_eq!(c.client.get_will_status(&a), WillStatus::Cancelled);
    assert_eq!(other_client.get_will_status(&b), WillStatus::Active);
    let t = TokenClient::new(&c.env, &c.token);
    assert_eq!(t.balance(&other), 200);
    assert_eq!(t.balance(&c.contract), 0);
}

#[test]
fn multi_contract_token_shared_across_wills() {
    let c = setup();
    let a = create(&c, 100);
    let b = create(&c, 300);
    assert_ne!(a, b);
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.contract), 400);
}

#[test]
fn error_trigger_before_deadline() {
    let c = setup();
    let id = create(&c, 100);
    assert!(c.client.try_trigger_will(&id, &None).is_err());
}

#[test]
fn error_release_before_grace_expires() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    assert!(c.client.try_release_inheritance(&id, &None).is_err());
    assert_eq!(c.client.get_will_status(&id), WillStatus::Triggered);
}

#[test]
fn error_unknown_will_and_double_release() {
    let c = setup();
    assert_eq!(
        c.client.try_get_will(&999),
        Err(Ok(WillError::WillNotFound.into()))
    );
    let id = create(&c, 100);
    advance(&c, 13 * DAY);
    c.client.trigger_will(&id, &None);
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&id, &None);
    assert!(c.client.try_release_inheritance(&id, &None).is_err());
    assert!(c.client.try_trigger_will(&id, &None).is_err());
}

#[test]
fn error_non_owner_cannot_cancel() {
    let c = setup();
    let id = create(&c, 100);
    let stranger = Address::generate(&c.env);
    assert_eq!(
        c.client.try_cancel_will(&id, &stranger),
        Err(Ok(WillError::NotOwner.into()))
    );
}
