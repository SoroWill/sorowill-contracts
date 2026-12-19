//! Edge-case testing (#889): boundaries and min/max values.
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

fn try_create(c: &Ctx, amount: i128, checkin: u64, grace: u64, n_heirs: u32) -> bool {
    let mut heirs = soroban_sdk::Vec::new(&c.env);
    for i in 0..n_heirs {
        let pct = if i == 0 {
            10_000 - 100 * (n_heirs - 1)
        } else {
            100
        };
        heirs.push_back(Beneficiary {
            address: Address::generate(&c.env),
            allocation: Allocation::Percentage(pct),
        });
    }
    c.client
        .try_create_will(
            &c.owner,
            &vec![&c.env, (c.token.clone(), amount)],
            &heirs,
            &checkin,
            &grace,
            &vec![&c.env],
            &0,
            &None,
            &0,
        )
        .is_ok()
}

#[test]
fn amount_boundaries() {
    let c = setup();
    assert!(!try_create(&c, 0, 10, 2, 1), "zero amount rejected");
    assert!(!try_create(&c, -1, 10, 2, 1), "negative amount rejected");
    assert!(try_create(&c, 1, 10, 2, 1), "minimum amount accepted");
    assert!(
        try_create(&c, 9_999, 10, 2, 1),
        "all remaining funds accepted"
    );
    assert!(!try_create(&c, 1, 10, 2, 1), "balance exhausted");
}

#[test]
fn period_boundaries() {
    let c = setup();
    assert!(!try_create(&c, 1, 0, 2, 1), "zero check-in period");
    assert!(!try_create(&c, 1, 10, 0, 1), "zero grace period");
    assert!(!try_create(&c, 1, 3_651, 2, 1), "check-in above max");
    assert!(!try_create(&c, 1, 10, 3_651, 1), "grace above max");
    assert!(try_create(&c, 1, 2, 1, 1), "minimum periods");
    assert!(try_create(&c, 1, 3_650, 3_649, 1), "maximum periods");
}

#[test]
fn beneficiary_count_boundaries() {
    let c = setup();
    assert!(!try_create(&c, 1, 10, 2, 0), "no beneficiaries");
    assert!(try_create(&c, 1, 10, 2, 1), "one beneficiary");
    assert!(
        try_create(&c, 1, 10, 2, will::MAX_BENEFICIARIES),
        "max beneficiaries"
    );
    assert!(
        !try_create(&c, 1, 10, 2, will::MAX_BENEFICIARIES + 1),
        "above max"
    );
}

#[test]
fn percentages_must_sum_to_exactly_10000() {
    let c = setup();
    for pct in [9_999u32, 10_001] {
        let r = c.client.try_create_will(
            &c.owner,
            &vec![&c.env, (c.token.clone(), 1_i128)],
            &vec![
                &c.env,
                Beneficiary {
                    address: c.heir.clone(),
                    allocation: Allocation::Percentage(pct),
                },
            ],
            &10,
            &2,
            &vec![&c.env],
            &0,
            &None,
            &0,
        );
        assert!(r.is_err(), "{pct} must be rejected");
    }
}

#[test]
fn deadline_exact_boundary() {
    let c = setup();
    let id = create(&c, 1);
    advance(&c, 10 * DAY - 1);
    assert!(
        c.client.try_trigger_will(&id, &None).is_err(),
        "one second early"
    );
    advance(&c, 2);
    c.client.trigger_will(&id, &None);
}

#[test]
fn unknown_ids_and_empty_pages() {
    let c = setup();
    assert!(c.client.try_get_will(&0).is_err());
    assert!(c.client.try_get_will(&u64::MAX).is_err());
    assert_eq!(c.client.get_wills_by_owner(&c.owner, &None, &10).len(), 0);
}
