//! Acceptance tests for issue #850: time-based contract liquidity locks.
//!
//! These tests describe the expected public API and intentionally fail to
//! compile until liquidity lock support is implemented.

#![cfg(test)]

use soroban_sdk::{testutils::Address as _, Address, Env};

use crate::{WillContract, WillContractClient};

#[test]
fn liquidity_lock_reports_locked_then_unlocks_at_deadline() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let admin = Address::generate(&env);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let locked_until = env.ledger().timestamp() + 7 * 86_400;

    client.lock_liquidity(&admin, &locked_until);
    assert!(client.is_liquidity_locked());
    assert_eq!(client.liquidity_unlock_time(), locked_until);

    env.ledger().with_mut(|ledger| ledger.timestamp = locked_until - 1);
    assert!(client.is_liquidity_locked());
    env.ledger().with_mut(|ledger| ledger.timestamp = locked_until);
    assert!(!client.is_liquidity_locked());
}
