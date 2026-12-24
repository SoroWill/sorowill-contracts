#![cfg(test)]

//! Coverage adjacent to issue #844 for adding funds to an active will.
//! Staking, yield accrual, and compounding are not current contract features.

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};
use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

#[test]
fn top_up_increases_the_token_balance_by_the_deposited_amount() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &2_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_i128)],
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
    client.top_up(&id, &owner, &token, &500);
    let will = client.get_will(&id);
    assert_eq!(will.balance, 1_500);
    assert_eq!(will.balances.get(token), Some(1_500));
}
