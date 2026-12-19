#![cfg(test)]

//! Issue #851: regression coverage for converting a will's locked asset
//! balances into beneficiary payouts, including percentage pricing and the
//! existing minimum-payout guard (`min_amount_out`).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    vec, Address, Env,
};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient, WillError};

const DAY: u64 = 86_400;

fn setup() -> (Env, WillContractClient<'static>, Address, Address, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let beneficiary_a = Address::generate(&env);
    let beneficiary_b = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(owner.clone()).address();
    StellarAssetClient::new(&env, &token).mint(&owner, &2_000_000);
    let contract = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract);
    (env, client, owner, beneficiary_a, beneficiary_b, token)
}

#[test]
fn redemption_pays_percentage_shares_and_rejects_excessive_minimum_output() {
    let (env, client, owner, beneficiary_a, beneficiary_b, token) = setup();
    let token_client = TokenClient::new(&env, &token);
    let will_id = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 1_000_000_i128)],
        &vec![
            &env,
            Beneficiary { address: beneficiary_a.clone(), allocation: Allocation::Percentage(6_000) },
            Beneficiary { address: beneficiary_b.clone(), allocation: Allocation::Percentage(4_000) },
        ],
        &90, &7, &vec![&env], &0, &None, &0,
    );
    env.ledger().with_mut(|ledger| ledger.timestamp += 91 * DAY);
    client.trigger_will(&will_id, &None);
    env.ledger().with_mut(|ledger| ledger.timestamp += 8 * DAY);

    let rejected = client.try_release_inheritance(&will_id, &Some((beneficiary_a.clone(), 600_001)));
    assert!(rejected.is_err(), "minimum output above the calculated 600,000 share must fail");
    assert_eq!(token_client.balance(&beneficiary_a), 0, "failed redemption must be atomic");

    client.release_inheritance(&will_id, &Some((beneficiary_a.clone(), 600_000)));
    assert_eq!(token_client.balance(&beneficiary_a), 600_000);
    assert_eq!(token_client.balance(&beneficiary_b), 400_000);
}
