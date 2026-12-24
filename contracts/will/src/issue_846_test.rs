#![cfg(test)]

//! Coverage adjacent to issue #846 for payouts from contract-held funds.
//! Insurance pools and a claim mechanism are not current contract features.

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

#[test]
fn release_transfers_the_entire_covered_balance_to_the_beneficiary() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let beneficiary = Address::generate(&env);
    let id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: beneficiary.clone(),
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
    env.ledger().with_mut(|l| l.timestamp += 91 * 86_400);
    client.trigger_will(&id, &None);
    env.ledger().with_mut(|l| l.timestamp += 8 * 86_400);
    client.release_inheritance(&id, &None);
    assert_eq!(TokenClient::new(&env, &token).balance(&beneficiary), 1_000);
    assert_eq!(TokenClient::new(&env, &token).balance(&client.address), 0);
}
