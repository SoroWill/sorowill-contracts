//! Tests for `failover` (#945).

#![cfg(test)]

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::failover::{
    clear_failover_target, failover_target, has_failover_target, last_synced_at,
    set_failover_target, sync_will_to_failover,
};
use crate::{access, Allocation, Beneficiary, WillContract, WillContractClient};

fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let token_address = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: Address::generate(&env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &90,
        &7,
        &vec![&env],
        &0,
        &None,
        &0,
    );

    (env, contract_id, owner, will_id)
}

fn init_admin(env: &Env, contract_id: &Address, admin: &Address) {
    env.as_contract(contract_id, || access::init_admin(env, admin));
}

#[test]
fn no_failover_target_configured_by_default() {
    let (env, contract_id, _owner, _will_id) = setup();
    env.as_contract(&contract_id, || {
        assert!(!has_failover_target(&env));
        assert_eq!(failover_target(&env), None);
    });
}

#[test]
fn admin_can_set_and_clear_the_failover_target() {
    let (env, contract_id, _owner, _will_id) = setup();
    let admin = Address::generate(&env);
    let standby = Address::generate(&env);
    init_admin(&env, &contract_id, &admin);

    env.as_contract(&contract_id, || {
        set_failover_target(&env, &standby);
    });
    env.as_contract(&contract_id, || {
        assert!(has_failover_target(&env));
        assert_eq!(failover_target(&env), Some(standby.clone()));

        clear_failover_target(&env);
        assert!(!has_failover_target(&env));
    });
}

#[test]
fn sync_is_a_noop_until_a_target_is_configured() {
    let (env, contract_id, _owner, will_id) = setup();
    let admin = Address::generate(&env);
    init_admin(&env, &contract_id, &admin);

    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);

    env.as_contract(&contract_id, || {
        assert_eq!(sync_will_to_failover(&env, &will), None);
        assert_eq!(last_synced_at(&env), None);
    });
}

#[test]
fn sync_produces_a_snapshot_and_records_the_sync_time_once_a_target_is_set() {
    let (env, contract_id, _owner, will_id) = setup();
    let admin = Address::generate(&env);
    let standby = Address::generate(&env);
    init_admin(&env, &contract_id, &admin);

    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);

    env.as_contract(&contract_id, || {
        set_failover_target(&env, &standby);
    });
    env.as_contract(&contract_id, || {
        let snapshot = sync_will_to_failover(&env, &will).expect("target is configured");
        assert_eq!(snapshot.schema_version, will.schema_version);
        assert_eq!(last_synced_at(&env), Some(env.ledger().timestamp()));
    });
}
