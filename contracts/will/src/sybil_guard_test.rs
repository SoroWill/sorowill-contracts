#![cfg(test)]
//! Tests for sybil resistance (#865).

use soroban_sdk::{
    contract, contractimpl, symbol_short,
    testutils::{Address as _, Ledger},
    Address, Env,
};

use crate::errors::WillError;
use crate::sybil_guard;

#[contract]
struct SybilHost;

#[contractimpl]
impl SybilHost {}

fn setup(env: &Env) -> Address {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    env.register(SybilHost, ())
}

#[test]
fn only_registered_verifiers_can_attest_and_attestations_expire() {
    let env = Env::default();
    let host = setup(&env);
    let verifier = Address::generate(&env);
    let stranger = Address::generate(&env);
    let user = Address::generate(&env);
    let until = 1_700_000_000 + 1_000;

    env.as_contract(&host, || {
        assert_eq!(
            sybil_guard::attest(&env, &stranger, &user, until),
            Err(WillError::NotAdmin)
        );
        sybil_guard::add_verifier(&env, &verifier);
    });
    env.as_contract(&host, || {
        assert_eq!(
            sybil_guard::require_verified(&env, &user),
            Err(WillError::IdentityNotVerified)
        );
        sybil_guard::attest(&env, &verifier, &user, until).unwrap();
        assert!(sybil_guard::is_verified(&env, &user));
        assert_eq!(sybil_guard::require_verified(&env, &user), Ok(()));
    });

    env.ledger().with_mut(|l| l.timestamp = until);
    env.as_contract(&host, || {
        assert_eq!(
            sybil_guard::require_verified(&env, &user),
            Err(WillError::IdentityNotVerified)
        );
    });
}

#[test]
fn revoked_or_removed_verifier_paths() {
    let env = Env::default();
    let host = setup(&env);
    let verifier = Address::generate(&env);
    let user = Address::generate(&env);
    env.as_contract(&host, || {
        sybil_guard::add_verifier(&env, &verifier);
        sybil_guard::attest(&env, &verifier, &user, 1_700_000_000 + 100).unwrap();
        sybil_guard::revoke(&env, &user);
        assert!(!sybil_guard::is_verified(&env, &user));
        sybil_guard::remove_verifier(&env, &verifier);
    });
    env.as_contract(&host, || {
        assert_eq!(
            sybil_guard::attest(&env, &verifier, &user, 1_700_000_000 + 100),
            Err(WillError::NotAdmin)
        );
    });
}

#[test]
fn rate_limit_blocks_after_budget_and_resets_next_window() {
    let env = Env::default();
    let host = setup(&env);
    let user = Address::generate(&env);
    let other = Address::generate(&env);
    env.as_contract(&host, || {
        for expected in 1..=3 {
            assert_eq!(
                sybil_guard::check_rate(&env, &user, symbol_short!("create"), 3, 3_600),
                Ok(expected)
            );
        }
        assert_eq!(
            sybil_guard::check_rate(&env, &user, symbol_short!("create"), 3, 3_600),
            Err(WillError::RateLimited)
        );
        // Budgets are per address and per action.
        assert_eq!(
            sybil_guard::check_rate(&env, &other, symbol_short!("create"), 3, 3_600),
            Ok(1)
        );
        assert_eq!(
            sybil_guard::check_rate(&env, &user, symbol_short!("check_in"), 3, 3_600),
            Ok(1)
        );
    });
    env.ledger().with_mut(|l| l.timestamp += 3_600);
    env.as_contract(&host, || {
        assert_eq!(
            sybil_guard::check_rate(&env, &user, symbol_short!("create"), 3, 3_600),
            Ok(1)
        );
    });
}

#[test]
fn minimum_deposit_blocks_dust_wills() {
    assert_eq!(
        sybil_guard::require_min_deposit(99, 100),
        Err(WillError::DepositTooSmall)
    );
    assert_eq!(sybil_guard::require_min_deposit(100, 100), Ok(()));
}
