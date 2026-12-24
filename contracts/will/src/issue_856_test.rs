#![cfg(test)]

//! Release allocation regression coverage for issue #856.
//!
//! These tests pin the current contract's deterministic fixed amount and
//! percentage split semantics, which are the allocation inputs a tax-aware
//! strategy would need to preserve.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn fixed_amount_is_paid_before_percentage_remainder_is_split() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let asset = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &asset).mint(&owner, &1_000_000);
    let token = TokenClient::new(&env, &asset);
    let client = WillContractClient::new(&env, &env.register(WillContract, ()));
    let fixed = Address::generate(&env);
    let first = Address::generate(&env);
    let second = Address::generate(&env);

    let id = client.create_will(
        &owner,
        &vec![&env, (asset, 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary {
                address: fixed.clone(),
                allocation: Allocation::FixedAmount(200_000),
            },
            Beneficiary {
                address: first.clone(),
                allocation: Allocation::Percentage(7_000),
            },
            Beneficiary {
                address: second.clone(),
                allocation: Allocation::Percentage(3_000),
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

    assert_eq!(token.balance(&fixed), 200_000);
    assert_eq!(token.balance(&first), 560_000);
    assert_eq!(token.balance(&second), 240_000);
}
