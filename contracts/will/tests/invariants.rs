//! Invariant testing (#885): invariant definitions checked by property tests.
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

use proptest::prelude::*;

/// Invariants: (1) token conservation: owner + contract + heir == minted supply;
/// (2) contract balance equals the sum of locked will balances;
/// (3) a released will holds nothing.
fn assert_invariants(c: &Ctx, ids: &[u64]) {
    let t = TokenClient::new(&c.env, &c.token);
    assert_eq!(
        t.balance(&c.owner) + t.balance(&c.contract) + t.balance(&c.heir),
        10_000
    );
    let locked: i128 = ids
        .iter()
        .map(|id| {
            let w = c.client.get_will(id);
            let s = c.client.get_will_status(id);
            if matches!(s, WillStatus::Released | WillStatus::Cancelled) {
                assert_eq!(w.balance, 0);
            }
            w.balance
        })
        .sum();
    assert_eq!(t.balance(&c.contract), locked);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_conservation_over_random_ops(
        amounts in proptest::collection::vec(1i128..1_000, 1..5),
        ops in proptest::collection::vec(0u8..4, 0..12),
    ) {
        let c = setup();
        let ids: std::vec::Vec<u64> = amounts.iter().map(|a| create(&c, *a)).collect();
        assert_invariants(&c, &ids);
        for (i, op) in ops.iter().enumerate() {
            let id = ids[i % ids.len()];
            match op {
                0 => { let _ = c.client.try_check_in(&id, &c.owner); }
                1 => { advance(&c, 4 * DAY); let _ = c.client.try_trigger_will(&id, &None); }
                2 => { advance(&c, 3 * DAY); let _ = c.client.try_release_inheritance(&id, &None); }
                _ => { let _ = c.client.try_cancel_will(&id, &c.owner); }
            }
            assert_invariants(&c, &ids);
        }
    }

    #[test]
    fn prop_will_ids_unique_and_increasing(n in 1usize..8) {
        let c = setup();
        let ids: std::vec::Vec<u64> = (0..n).map(|_| create(&c, 1)).collect();
        for w in ids.windows(2) { prop_assert!(w[0] < w[1]); }
    }
}

#[test]
fn invariant_checkin_never_moves_funds() {
    let c = setup();
    let id = create(&c, 250);
    advance(&c, DAY);
    c.client.check_in(&id, &c.owner);
    assert_eq!(c.client.get_will(&id).balance, 250);
}

#[test]
fn invariant_coverage_every_terminal_status_has_zero_balance() {
    let c = setup();
    let a = create(&c, 10);
    let b = create(&c, 20);
    c.client.cancel_will(&a, &c.owner);
    advance(&c, 13 * DAY);
    c.client.trigger_will(&b, &None);
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&b, &None);
    assert_invariants(&c, &[a, b]);
}
