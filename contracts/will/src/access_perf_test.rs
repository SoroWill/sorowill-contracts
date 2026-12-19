use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

const DAY: u64 = 86_400;

struct T {
    env: Env,
    c: WillContractClient<'static>,
    owner: Address,
    heir: Address,
    token: Address,
    admin: Address,
}

fn setup() -> T {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(DAY);
    let owner = Address::generate(&env);
    let heir = Address::generate(&env);
    let admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &10_000);
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(&env, &id);
    c.set_admin(&admin);
    T {
        env,
        c,
        owner,
        heir,
        token,
        admin,
    }
}

fn create(t: &T, to: &Address) -> Result<u64, ()> {
    t.c.try_create_will(
        &t.owner,
        &vec![&t.env, (t.token.clone(), 100_i128)],
        &vec![
            &t.env,
            Beneficiary {
                address: to.clone(),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &10,
        &2,
        &vec![&t.env],
        &0,
        &None,
        &0,
    )
    .map(|r| r.unwrap())
    .map_err(|_| ())
}

#[test]
fn admin_set_once_and_required() {
    let t = setup();
    assert_eq!(t.c.get_admin(), Some(t.admin.clone()));
    assert_eq!(
        t.c.try_set_admin(&t.heir),
        Err(Ok(WillError::AdminAlreadySet.into()))
    );
}

#[test]
fn admin_functions_fail_without_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(&env, &id);
    let a = Address::generate(&env);
    assert_eq!(
        c.try_set_blacklisted(&a, &true),
        Err(Ok(WillError::NotAdmin.into()))
    );
    assert_eq!(
        c.try_set_whitelisted(&a, &true),
        Err(Ok(WillError::NotAdmin.into()))
    );
}

#[test]
fn blacklist_blocks_beneficiary_and_owner_then_unblocks() {
    let t = setup();
    t.c.set_blacklisted(&t.heir, &true);
    assert!(t.c.is_blacklisted(&t.heir));
    assert_eq!(
        t.c.try_create_will(
            &t.owner,
            &vec![&t.env, (t.token.clone(), 100_i128)],
            &vec![
                &t.env,
                Beneficiary {
                    address: t.heir.clone(),
                    allocation: Allocation::Percentage(10_000)
                }
            ],
            &10,
            &2,
            &vec![&t.env],
            &0,
            &None,
            &0,
        ),
        Err(Ok(WillError::AddressBlacklisted.into()))
    );
    t.c.set_blacklisted(&t.heir, &false);
    assert!(create(&t, &t.heir).is_ok());
    t.c.set_blacklisted(&t.owner, &true);
    assert!(create(&t, &t.heir).is_err());
}

#[test]
fn whitelist_enforced_only_when_enabled() {
    let t = setup();
    assert!(!t.c.whitelist_enabled());
    assert!(create(&t, &t.heir).is_ok(), "open when disabled");
    t.c.set_whitelist_enabled(&true);
    assert!(create(&t, &t.heir).is_err(), "nobody whitelisted");
    t.c.set_whitelisted(&t.owner, &true);
    assert!(create(&t, &t.heir).is_err(), "heir not whitelisted");
    t.c.set_whitelisted(&t.heir, &true);
    assert!(t.c.is_whitelisted(&t.heir));
    assert!(create(&t, &t.heir).is_ok());
    t.c.set_whitelisted(&t.heir, &false);
    assert!(create(&t, &t.heir).is_err());
}

#[test]
fn blacklist_overrides_whitelist() {
    let t = setup();
    t.c.set_whitelist_enabled(&true);
    t.c.set_whitelisted(&t.owner, &true);
    t.c.set_whitelisted(&t.heir, &true);
    t.c.set_blacklisted(&t.heir, &true);
    assert!(create(&t, &t.heir).is_err());
}

#[test]
fn dashboard_counts_and_alerts() {
    let t = setup();
    let d = t.c.get_performance_dashboard();
    assert_eq!((d.creates, d.triggered_backlog, d.alert), (0, 0, false));
    let id = create(&t, &t.heir).unwrap();
    let _ = create(&t, &t.heir);
    t.env.ledger().set_timestamp(DAY + 11 * DAY);
    t.c.trigger_will(&id, &None);
    let d = t.c.get_performance_dashboard();
    assert_eq!((d.creates, d.triggers, d.triggered_backlog), (2, 1, 1));
    assert!(!d.alert);
    t.c.set_alert_threshold(&0);
    assert!(t.c.get_performance_dashboard().alert);
    t.env.ledger().set_timestamp(DAY + 14 * DAY);
    t.c.release_inheritance(&id, &None);
    let d = t.c.get_performance_dashboard();
    assert_eq!((d.releases, d.triggered_backlog, d.alert), (1, 0, false));
}

#[test]
fn failed_calls_are_not_counted() {
    let t = setup();
    let id = create(&t, &t.heir).unwrap();
    assert!(t.c.try_trigger_will(&id, &None).is_err());
    assert_eq!(t.c.get_performance_dashboard().triggers, 0);
}

#[test]
fn gas_estimate_bounds_release_transfers() {
    let t = setup();
    let id = create(&t, &t.heir).unwrap();
    let g = t.c.estimate_release_cost(&id);
    assert_eq!(g.payout_transfers, 1);
    assert!(g.within_limit);
    assert!(t.c.try_estimate_release_cost(&999).is_err());
}
