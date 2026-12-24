#![cfg(test)]

//! Issue #852: asset compounding coverage for repeated funding cycles. The
//! current will API compounds by accumulating deposits in the same asset;
//! release pays the resulting balance without a separate frequency scheduler.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

const DAY: u64 = 86_400;

#[test]
fn repeated_same_token_funding_is_accumulated_and_paid_out_as_compounded_balance() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let beneficiary = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &2_000_000);
    let token_client = TokenClient::new(&env, &token);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_000_i128)],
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
    // Two successive deposits model reinvested yield becoming principal.
    client.top_up(&will_id, &owner, &token, &100_000);
    client.top_up(&will_id, &owner, &token, &50_000);
    let funded = client.get_will(&will_id);
    assert_eq!(funded.balances.get(token.clone()), Some(1_150_000));
    assert_eq!(
        funded.balance, 1_150_000,
        "legacy primary balance must track accumulated funds"
    );

    env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|ledger| ledger.timestamp += 8 * DAY);
    client.release_inheritance(&will_id, &None);

    assert_eq!(token_client.balance(&beneficiary), 1_150_000);
    assert_eq!(token_client.balance(&client.address), 0);
}
