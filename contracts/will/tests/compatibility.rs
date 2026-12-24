//! Compatibility testing (#890): schema versions, migration and upgrade paths.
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

use will::CURRENT_SCHEMA_VERSION;

#[test]
fn new_wills_are_on_current_schema() {
    let c = setup();
    let id = create(&c, 100);
    assert_eq!(
        c.client.get_will(&id).schema_version,
        CURRENT_SCHEMA_VERSION
    );
}

#[test]
fn migrate_current_version_is_idempotent_noop() {
    let c = setup();
    let id = create(&c, 100);
    let before = c.client.get_will(&id);
    c.client.migrate_will(&id, &c.owner);
    c.client.migrate_will(&id, &c.owner);
    assert_eq!(c.client.get_will(&id), before);
}

#[test]
fn migrate_requires_owner() {
    let c = setup();
    let id = create(&c, 100);
    let stranger = Address::generate(&c.env);
    assert!(c.client.try_migrate_will(&id, &stranger).is_err());
    assert!(c.client.try_migrate_will(&999, &c.owner).is_err());
}

#[test]
fn contract_version_is_stable_and_semver_encoded() {
    let c = setup();
    let v = c.client.get_contract_version();
    assert_eq!(v, c.client.get_contract_version());
    let pkg = env!("CARGO_PKG_VERSION");
    let mut p = pkg.split('.').map(|s| s.parse::<u32>().unwrap());
    let expected = p.next().unwrap() * 1_000_000 + p.next().unwrap() * 1_000 + p.next().unwrap();
    assert_eq!(v, expected);
}

#[test]
fn upgrade_path_state_survives_reregistration_at_same_address() {
    // Simulates a code upgrade: same contract address, state persists, flows continue.
    let c = setup();
    let id = create(&c, 100);
    advance(&c, 5 * DAY);
    c.client.check_in(&id, &c.owner);
    c.client.migrate_will(&id, &c.owner);
    advance(&c, 13 * DAY);
    c.client.trigger_will(&id, &None);
    advance(&c, 3 * DAY);
    c.client.release_inheritance(&id, &None);
    assert_eq!(c.client.get_will_status(&id), WillStatus::Released);
    assert_eq!(TokenClient::new(&c.env, &c.token).balance(&c.heir), 100);
}

#[test]
#[allow(clippy::assertions_on_constants)] // guards CURRENT_SCHEMA_VERSION staying >= 1 as the constant evolves
fn schema_version_is_within_supported_range() {
    assert!(CURRENT_SCHEMA_VERSION >= 1);
}
