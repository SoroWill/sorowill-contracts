#![cfg(test)]

//! Coverage adjacent to issue #845 for the existing guardian voting mechanism.
//! Upgrade proposals and governance token voting are not currently exposed.

use crate::{Allocation, Beneficiary, GuardianVoteReason, WillContract, WillContractClient};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

#[test]
fn guardian_quorum_requires_and_records_distinct_votes() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &100_000);
    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);
    let g1 = Address::generate(&env);
    let g2 = Address::generate(&env);
    let id = client.create_will(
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
        &vec![&env, g1.clone(), g2.clone()],
        &2,
        &None,
        &0,
    );
    client.accept_guardian_role(&id, &g1);
    client.accept_guardian_role(&id, &g2);
    env.ledger().with_mut(|l| l.timestamp += 8 * 86_400);
    client.guardian_trigger(&id, &g1, &GuardianVoteReason::Unreachable);
    let after_one = client.get_will(&id);
    assert_eq!(after_one.guardian_votes, 1);
    client.guardian_trigger(&id, &g2, &GuardianVoteReason::Unreachable);
    let after_quorum = client.get_will(&id);
    // Matches `update_guardians_threshold_test`: the tally that reached
    // quorum is left in place on the now-`Released` will, not reset to 0.
    assert_eq!(after_quorum.guardian_votes, 2);
    assert_eq!(after_quorum.status, crate::WillStatus::Released);
}
