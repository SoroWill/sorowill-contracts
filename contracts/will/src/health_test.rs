use crate::{storage, HealthStatus, WillContract, WillContractClient, WillError};
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

fn setup() -> (Env, WillContractClient<'static>, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(86_400);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000);
    let id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &id);
    let heir = Address::generate(&env);
    let will = client.create_will(
        &owner,
        &vec![&env, (token, 100_i128)],
        &vec![
            &env,
            crate::Beneficiary {
                address: heir,
                allocation: crate::Allocation::Percentage(10_000),
            },
        ],
        &10,
        &2,
        &vec![&env],
        &0,
        &None,
        &0,
    );
    (env, client, id, will)
}

#[test]
fn verify_clean_will_is_ok() {
    let (_e, client, _id, will) = setup();
    let v = client.verify_will_state(&will);
    assert!(v.ok && v.issues.is_empty());
    assert_eq!(v.will_id, will);
}

#[test]
fn verify_reports_corruption() {
    let (env, client, id, will) = setup();
    env.as_contract(&id, || {
        let mut w = storage::load_will(&env, will).unwrap();
        w.balance = -5;
        storage::save_will(&env, &w);
    });
    let v = client.verify_will_state(&will);
    assert!(!v.ok);
    assert!(v.issues.contains(symbol_short!("NEG_BAL")));
    assert!(v.issues.contains(symbol_short!("MIRROR")));
}

#[test]
fn verify_unknown_will_errors() {
    let (_e, client, _id, _w) = setup();
    assert_eq!(
        client.try_verify_will_state(&999),
        Err(Ok(WillError::WillNotFound.into()))
    );
}

#[test]
fn health_check_healthy_then_degraded_then_repaired() {
    let (env, client, id, _w) = setup();
    let r = client.health_check();
    assert_eq!(r.status, HealthStatus::Healthy);
    assert!(!r.alert && r.stats_consistent);
    assert_eq!(r.active_will_count, 1);
    env.as_contract(&id, || {
        let mut s = storage::get_protocol_stats(&env);
        s.active_will_count = 7;
        storage::save_protocol_stats(&env, &s);
    });
    let r = client.health_check();
    assert_eq!(r.status, HealthStatus::Degraded);
    assert!(r.alert && !r.stats_consistent);
    client.repair_protocol_stats();
    assert_eq!(client.health_check().status, HealthStatus::Healthy);
}
