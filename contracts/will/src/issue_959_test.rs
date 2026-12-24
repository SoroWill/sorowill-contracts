#![cfg(test)]

//! Tests for contract checkpointing (#959).

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env,
};

use crate::contract_checkpoint::{
    create_checkpoint, list_checkpoints, restore_checkpoint, MAX_CHECKPOINTS,
};
use crate::errors::WillError;
use crate::{storage, Allocation, Beneficiary, WillContract, WillContractClient};

fn setup() -> (Env, Address, Address, u64) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let owner = Address::generate(&env);
    let token_address = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token_address).mint(&owner, &1_000_000);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let will_id = client.create_will(
        &owner,
        &vec![&env, (token_address, 1_000_000_i128)],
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

    (env, contract_id, owner, will_id)
}

#[test]
fn creating_a_checkpoint_returns_an_increasing_index() {
    let (env, contract_id, owner, will_id) = setup();
    let i0 = env.as_contract(&contract_id, || {
        create_checkpoint(&env, will_id, &owner).unwrap()
    });
    let i1 = env.as_contract(&contract_id, || {
        create_checkpoint(&env, will_id, &owner).unwrap()
    });
    assert_eq!(i0, 0);
    assert_eq!(i1, 1);
    env.as_contract(&contract_id, || {
        assert_eq!(list_checkpoints(&env, will_id).len(), 2);
    });
}

#[test]
fn restoring_a_checkpoint_brings_back_its_snapshot() {
    let (env, contract_id, owner, will_id) = setup();
    let checkpoint = env.as_contract(&contract_id, || {
        let checkpoint = create_checkpoint(&env, will_id, &owner).unwrap();

        let mut will = storage::load_will(&env, will_id).unwrap();
        will.balance = 1;
        storage::save_will(&env, &will);
        checkpoint
    });

    env.as_contract(&contract_id, || {
        restore_checkpoint(&env, will_id, checkpoint, &owner).unwrap();
        assert_eq!(
            storage::load_will(&env, will_id).unwrap().balance,
            1_000_000
        );
    });
}

#[test]
fn restoring_an_unknown_checkpoint_fails() {
    let (env, contract_id, owner, will_id) = setup();
    env.as_contract(&contract_id, || {
        assert_eq!(
            restore_checkpoint(&env, will_id, 99, &owner),
            Err(WillError::CheckpointNotFound)
        );
    });
}

#[test]
fn checkpoint_storage_is_bounded_and_prunes_the_oldest() {
    let (env, contract_id, owner, will_id) = setup();
    let mut created = soroban_sdk::Vec::new(&env);
    for _ in 0..(MAX_CHECKPOINTS + 2) {
        let idx = env.as_contract(&contract_id, || {
            create_checkpoint(&env, will_id, &owner).unwrap()
        });
        created.push_back(idx);
    }

    env.as_contract(&contract_id, || {
        let retained = list_checkpoints(&env, will_id);
        assert_eq!(retained.len(), MAX_CHECKPOINTS);
    });

    // The two oldest indices must have been pruned and are no longer
    // restorable.
    env.as_contract(&contract_id, || {
        assert_eq!(
            restore_checkpoint(&env, will_id, created.get(0).unwrap(), &owner),
            Err(WillError::CheckpointNotFound)
        );
    });
    env.as_contract(&contract_id, || {
        assert_eq!(
            restore_checkpoint(&env, will_id, created.get(1).unwrap(), &owner),
            Err(WillError::CheckpointNotFound)
        );
    });

    // The most recent checkpoint is still restorable.
    let newest = created.get(created.len() - 1).unwrap();
    env.as_contract(&contract_id, || {
        restore_checkpoint(&env, will_id, newest, &owner).unwrap();
    });
}

#[test]
fn only_the_owner_may_checkpoint_or_restore() {
    let (env, contract_id, owner, will_id) = setup();
    let stranger = Address::generate(&env);
    env.as_contract(&contract_id, || {
        assert_eq!(
            create_checkpoint(&env, will_id, &stranger),
            Err(WillError::NotOwner)
        );
    });
    let checkpoint = env.as_contract(&contract_id, || {
        create_checkpoint(&env, will_id, &owner).unwrap()
    });
    env.as_contract(&contract_id, || {
        assert_eq!(
            restore_checkpoint(&env, will_id, checkpoint, &stranger),
            Err(WillError::NotOwner)
        );
    });
}
