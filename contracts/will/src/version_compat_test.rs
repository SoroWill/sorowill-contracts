#![cfg(test)]
//! Tests for the version compatibility matrix (#873).

use soroban_sdk::Env;

use crate::errors::WillError;
use crate::migration::{CURRENT_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION};
use crate::version_compat::{check_client, check_schema, encode, matrix, CompatLevel, MATRIX};
use crate::CONTRACT_VERSION;

#[test]
fn current_and_recent_clients_are_fully_supported() {
    assert_eq!(check_client(CONTRACT_VERSION), Ok(CompatLevel::Full));
    assert_eq!(check_client(encode(1, 3, 0)), Ok(CompatLevel::Full));
}

#[test]
fn old_clients_are_deprecated_but_served() {
    assert_eq!(check_client(encode(1, 0, 0)), Ok(CompatLevel::Deprecated));
    assert_eq!(check_client(encode(1, 2, 999)), Ok(CompatLevel::Deprecated));
}

#[test]
fn newer_or_foreign_major_clients_are_incompatible() {
    assert_eq!(
        check_client(CONTRACT_VERSION + 1),
        Err(WillError::IncompatibleVersion)
    );
    assert_eq!(
        check_client(encode(2, 0, 0)),
        Err(WillError::IncompatibleVersion)
    );
    assert_eq!(
        check_client(encode(0, 9, 0)),
        Err(WillError::IncompatibleVersion)
    );
}

#[test]
fn matrix_rows_are_ordered_and_do_not_overlap() {
    for pair in MATRIX.windows(2) {
        assert!(pair[0].client_max < pair[1].client_min);
    }
    for row in MATRIX.iter() {
        assert!(row.client_min <= row.client_max);
    }
    assert_eq!(MATRIX.last().unwrap().client_max, CONTRACT_VERSION);
    let env = Env::default();
    assert_eq!(matrix(&env).len(), MATRIX.len() as u32);
}

#[test]
fn schema_versions_follow_the_migration_bounds() {
    assert_eq!(check_schema(CURRENT_SCHEMA_VERSION), Ok(()));
    assert_eq!(check_schema(MIN_SUPPORTED_SCHEMA_VERSION), Ok(()));
    assert_eq!(
        check_schema(CURRENT_SCHEMA_VERSION + 1),
        Err(WillError::IncompatibleVersion)
    );
}
