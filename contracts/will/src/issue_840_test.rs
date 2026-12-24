#![cfg(test)]

//! Guardian quorum regression coverage associated with issue #840.
//!
//! This exercises the contract's existing multi-guardian authorization path.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::{
    Allocation, Beneficiary, GuardianVoteReason, WillContract, WillContractClient, WillStatus,
};

#[test]
fn two_guardians_are_required_to_reach_release_quorum() {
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
    let guardian_a = Address::generate(&env);
    let guardian_b = Address::generate(&env);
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
        &vec![&env, guardian_a.clone(), guardian_b.clone()],
        &2,
        &None,
        &0,
    );
    client.accept_guardian_role(&will_id, &guardian_a);
    client.accept_guardian_role(&will_id, &guardian_b);
    env.ledger().with_mut(|l| l.timestamp += 8 * 86_400);

    client.guardian_trigger(&will_id, &guardian_a, &GuardianVoteReason::Deceased);
    let first_vote = client.get_will(&will_id);
    assert_eq!(first_vote.guardian_votes, 1);
    assert_eq!(first_vote.status, WillStatus::Active);

    client.guardian_trigger(&will_id, &guardian_b, &GuardianVoteReason::Deceased);
    assert_eq!(client.get_will(&will_id).status, WillStatus::Released);
}
