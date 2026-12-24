#![cfg(test)]

//! Release-time condition regression coverage for issue #858.
//! A will must remain undistributed until its grace-period condition is met.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

#[test]
fn release_is_rejected_until_grace_period_condition_is_met() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let asset = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &asset).mint(&owner, &100_000);
    let token = TokenClient::new(&env, &asset);
    let client = WillContractClient::new(&env, &env.register(WillContract, ()));
    let beneficiary = Address::generate(&env);
    let id = client.create_will(
        &owner,
        &vec![&env, (asset, 100_000_i128)],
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
    let result = client.try_release_inheritance(&id, &None);
    assert_eq!(result, Err(Ok(WillError::GracePeriodNotExpired.into())));
    assert_eq!(token.balance(&beneficiary), 0);
    assert_eq!(token.balance(&client.address), 100_000);

    env.ledger().with_mut(|l| l.timestamp += 8 * 86_400);
    client.release_inheritance(&id, &None);
    assert_eq!(token.balance(&beneficiary), 100_000);
    assert_eq!(token.balance(&client.address), 0);
}
