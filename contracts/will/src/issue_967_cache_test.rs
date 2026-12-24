#![cfg(test)]

//! Tests for the will-read cache's hit/miss counters (#967).

use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, Address, Env};

use crate::{Allocation, Beneficiary, WillContract, WillContractClient};

#[test]
fn get_cache_stats_tracks_hits_and_misses() {
    let env = Env::default();
    env.mock_all_auths();
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let before = client.get_cache_stats();

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token, 100_000_i128)],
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

    // A fresh will is read via `emergency_checkin`'s shared `load_will` path
    // indirectly through any owner-scoped read; `get_will` is the simplest.
    let _ = client.get_will(&will_id);
    let _ = client.get_will(&will_id);

    let after = client.get_cache_stats();
    assert!(
        after.hits + after.misses > before.hits + before.misses,
        "reading a will must move the cache's hit/miss counters"
    );
}
