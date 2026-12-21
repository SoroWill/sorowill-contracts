#![cfg(test)]

//! Tests for issue #916: version views (`will_version_info`).

use crate::makeem_state_machine_test::setup;
use crate::will_version_info::{is_compatible, major_of};
use crate::{WillContractClient, CONTRACT_VERSION, CURRENT_SCHEMA_VERSION};

#[test]
fn version_info_reports_current_versions() {
    let (env, id, _owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    let info = client.mk_version_info(&will_id);
    assert_eq!(info.contract_version, CONTRACT_VERSION);
    assert_eq!(info.contract_version, client.get_contract_version());
    assert_eq!(info.schema_current, CURRENT_SCHEMA_VERSION);
    assert_eq!(info.will_schema, CURRENT_SCHEMA_VERSION);
    assert!(!info.needs_migration);
}

#[test]
fn version_info_missing_will_fails() {
    let (env, id, _owner, will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    assert!(client.try_mk_version_info(&(will_id + 99)).is_err());
}

#[test]
fn version_compat_same_major_not_newer() {
    assert!(is_compatible(CONTRACT_VERSION));
    assert!(is_compatible(major_of(CONTRACT_VERSION) * 1_000_000));
    assert!(!is_compatible(CONTRACT_VERSION + 1));
    assert!(!is_compatible(CONTRACT_VERSION + 1_000_000));
}

#[test]
fn version_compat_view_matches_helper() {
    let (env, id, _owner, _will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    assert!(client.mk_is_compatible(&CONTRACT_VERSION));
    assert!(!client.mk_is_compatible(&(CONTRACT_VERSION + 1)));
}

#[test]
fn version_schema_support_bounds() {
    let (env, id, _owner, _will_id) = setup(0);
    let client = WillContractClient::new(&env, &id);
    assert!(client.mk_schema_supported(&CURRENT_SCHEMA_VERSION));
    assert!(!client.mk_schema_supported(&(CURRENT_SCHEMA_VERSION + 1)));
}
