#![cfg(test)]

//! Tests for contract isolation (#957).

use soroban_sdk::Env;

use crate::contract_isolation::{
    acquire_lock, is_locked, release_lock, with_isolation, IsolationLevel,
};
use crate::errors::WillError;
use crate::WillContract;

#[test]
fn exclusive_lock_conflicts_with_any_other_lock() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let will_id = 1u64;

    env.as_contract(&contract_id, || {
        assert!(!is_locked(&env, will_id));
        acquire_lock(&env, will_id, IsolationLevel::Exclusive).unwrap();
        assert!(is_locked(&env, will_id));

        assert_eq!(
            acquire_lock(&env, will_id, IsolationLevel::ReadOnly),
            Err(WillError::IsolationConflict)
        );
        assert_eq!(
            acquire_lock(&env, will_id, IsolationLevel::Exclusive),
            Err(WillError::IsolationConflict)
        );

        release_lock(&env, will_id);
        assert!(!is_locked(&env, will_id));
    });
}

#[test]
fn multiple_readonly_locks_may_coexist() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let will_id = 2u64;

    env.as_contract(&contract_id, || {
        acquire_lock(&env, will_id, IsolationLevel::ReadOnly).unwrap();
        acquire_lock(&env, will_id, IsolationLevel::ReadOnly).unwrap();
        assert_eq!(
            acquire_lock(&env, will_id, IsolationLevel::Exclusive),
            Err(WillError::IsolationConflict)
        );

        release_lock(&env, will_id);
        assert!(is_locked(&env, will_id), "one reader still holds the lock");
        release_lock(&env, will_id);
        assert!(!is_locked(&env, will_id));
    });
}

#[test]
fn locks_on_different_wills_do_not_interfere() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());

    env.as_contract(&contract_id, || {
        acquire_lock(&env, 10, IsolationLevel::Exclusive).unwrap();
        acquire_lock(&env, 20, IsolationLevel::Exclusive).unwrap();
        assert!(is_locked(&env, 10));
        assert!(is_locked(&env, 20));
    });
}

#[test]
fn with_isolation_releases_the_lock_even_on_error() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let will_id = 3u64;

    env.as_contract(&contract_id, || {
        let result: Result<(), WillError> =
            with_isolation(&env, will_id, IsolationLevel::Exclusive, || {
                Err(WillError::WillNotFound)
            });
        assert_eq!(result, Err(WillError::WillNotFound));
        assert!(
            !is_locked(&env, will_id),
            "lock must be released after f() errors"
        );
    });
}

#[test]
fn with_isolation_blocks_reentrant_conflicting_access() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let will_id = 4u64;

    env.as_contract(&contract_id, || {
        let outer = with_isolation(&env, will_id, IsolationLevel::Exclusive, || {
            // A nested attempt to take an exclusive lock on the same will while
            // the outer one is still held must conflict.
            acquire_lock(&env, will_id, IsolationLevel::Exclusive)
        });
        assert_eq!(outer, Err(WillError::IsolationConflict));
        assert!(
            !is_locked(&env, will_id),
            "outer lock released after with_isolation returns"
        );
    });
}
