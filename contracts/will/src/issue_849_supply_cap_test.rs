//! Acceptance tests for issue #849: an administrator controlled supply cap.
//!
//! These tests define the expected behavior before the production API exists.

#![cfg(test)]

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

#[test]
fn supply_cap_blocks_new_locks_and_admin_can_raise_it() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let beneficiary = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(admin.clone()).address();
    StellarAssetClient::new(&env, &token_id).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    client.set_supply_cap(&admin, &500_000);
    assert_eq!(client.supply_cap(), 500_000);
    let result = client.try_create_will(
        &owner,
        &vec![&env, (token_id.clone(), 500_001)],
        &vec![&env, Beneficiary { address: beneficiary, allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );
    assert_eq!(result, Err(Ok(WillError::SupplyCapExceeded)));

    client.set_supply_cap(&admin, &1_000_000);
    let accepted = client.create_will(
        &owner,
        &vec![&env, (token_id, 750_000)],
        &vec![&env, Beneficiary { address: Address::generate(&env), allocation: Allocation::Percentage(10_000) }],
        &90, &7, &vec![&env], &0, &None, &0,
    );
    assert!(accepted > 0);
}
