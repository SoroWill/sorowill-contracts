//! Chaos testing (#886): fault injection, hostile ledger conditions and recovery.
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
fn chaos_failed_call_leaves_state_untouched() {
    let c = setup();
    let id = create(&c, 100);
    let before = c.client.get_will(&id);
    // Fault injection: premature trigger and unauthorized cancel both fail.
    assert!(c.client.try_trigger_will(&id, &None).is_err());
    let stranger = Address::generate(&c.env);
    assert!(c.client.try_cancel_will(&id, &stranger).is_err());
    assert_eq!(c.client.get_will(&id), before);
}

#[test]
fn chaos_rewound_clock_cannot_unlock_early_release() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    c.env.ledger().set_timestamp(DAY); // reorg: time rewinds
    assert!(c.client.try_release_inheritance(&id, &None).is_err());
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.heir), 0);
}

#[test]
fn chaos_retried_transactions_do_not_double_apply() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    assert!(c.client.try_trigger_will(&id, &None).is_err());
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&id, &None);
    for _ in 0..3 {
        assert!(c.client.try_release_inheritance(&id, &None).is_err());
    }
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.heir), 100);
}

#[test]
fn chaos_recovery_owner_checkin_during_grace() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    c.client.emergency_checkin(&id, &c.owner);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Active);
    advance(&c, 3 * DAY);
    assert!(c.client.try_release_inheritance(&id, &None).is_err());
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.contract), 100);
}

#[test]
fn chaos_late_checkin_after_grace_is_refused() {
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 11 * DAY);
    c.client.trigger_will(&id, &None);
    advance(&c, 3 * DAY);
    assert!(c.client.try_check_in(&id, &c.owner).is_err());
}

#[test]
fn chaos_insufficient_funds_rejected_atomically() {
    let c = setup();
    let next = c.client.try_create_will(
        &c.owner,
        &vec![&c.env, (c.token.clone(), 1_000_000_i128)],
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
    assert!(next.is_err());
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.owner), 10_000);
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.contract), 0);
}
