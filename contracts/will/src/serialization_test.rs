//! Tests for `serialization` (#947, #948).

#![cfg(test)]

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::serialization::{deserialize_will, serialize_will, SNAPSHOT_FORMAT_VERSION};
use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

fn setup() -> (Env, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();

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

    (env, contract_id, will_id)
}

#[test]
fn a_will_round_trips_through_serialize_and_deserialize() {
    let (env, contract_id, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);

    let snapshot = serialize_will(&env, &will);
    assert_eq!(snapshot.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(snapshot.schema_version, will.schema_version);

    let restored = deserialize_will(&env, &snapshot).expect("round-trip should succeed");
    assert_eq!(restored, will);
}

#[test]
fn a_tampered_payload_fails_the_checksum_check() {
    let (env, contract_id, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);
    let mut snapshot = serialize_will(&env, &will);

    // Flip one byte of the payload without recomputing the checksum.
    let mut tampered = soroban_sdk::Bytes::new(&env);
    tampered.append(&snapshot.payload.slice(1..snapshot.payload.len()));
    tampered.insert(0, snapshot.payload.get(0).unwrap() ^ 0xFF);
    snapshot.payload = tampered;

    assert_eq!(
        deserialize_will(&env, &snapshot),
        Err(WillError::MigrationInvariantViolation)
    );
}

#[test]
fn an_unknown_format_version_is_rejected() {
    let (env, contract_id, will_id) = setup();
    let client = WillContractClient::new(&env, &contract_id);
    let will = client.get_will(&will_id);
    let mut snapshot = serialize_will(&env, &will);
    snapshot.format_version = SNAPSHOT_FORMAT_VERSION + 1;

    assert_eq!(
        deserialize_will(&env, &snapshot),
        Err(WillError::UnsupportedSchemaVersion)
    );
}
