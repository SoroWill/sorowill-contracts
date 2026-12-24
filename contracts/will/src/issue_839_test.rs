#![cfg(test)]

//! Settings regression coverage associated with issue #839.
//!
//! The contract currently exposes owner-authorized per-will settings updates;
//! this test protects the existing period-setting behavior.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn owner_can_change_period_settings_and_unspecified_settings_are_preserved() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 1_000_i128)],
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
        &1,
        &None,
        &0,
    );

    client.update_periods(&will_id, &owner, &Some(120), &None);

    let updated = client.get_will(&will_id);
    assert_eq!(updated.checkin_period_days, 120);
    assert_eq!(updated.grace_period_days, 7);
}
