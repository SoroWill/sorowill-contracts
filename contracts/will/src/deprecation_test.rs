#![cfg(test)]
//! Tests for the deprecation path (#874).

use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Events, Ledger},
    Address, Env, String,
};

use crate::deprecation::{self, DeprecationPhase, MIN_NOTICE_SECONDS};
use crate::errors::WillError;

#[contract]
struct DeprecationHost;

#[contractimpl]
impl DeprecationHost {}

const T0: u64 = 1_700_000_000;

fn setup(env: &Env) -> Address {
    env.ledger().set_timestamp(T0);
    env.register(DeprecationHost, ())
}

fn guide(env: &Env) -> String {
    String::from_str(env, "docs/migration-guide-deprecation.md")
}

#[test]
fn phases_move_from_active_to_deprecated_to_sunset() {
    let env = Env::default();
    let host = setup(&env);
    let replacement = Address::generate(&env);
    env.as_contract(&host, || {
        assert_eq!(deprecation::phase(&env), DeprecationPhase::Active);
        assert_eq!(deprecation::ensure_not_sunset(&env), Ok(()));

        let notice = deprecation::announce(
            &env,
            1_004_000,
            T0 + MIN_NOTICE_SECONDS,
            Some(replacement.clone()),
            guide(&env),
        )
        .unwrap();
        assert_eq!(notice.replacement, Some(replacement));
        assert_eq!(env.events().all().events().len(), 1, "deprecat event");
        assert_eq!(deprecation::phase(&env), DeprecationPhase::Deprecated);
        assert_eq!(deprecation::ensure_not_sunset(&env), Ok(()));
    });
    env.ledger()
        .with_mut(|l| l.timestamp = T0 + MIN_NOTICE_SECONDS);
    env.as_contract(&host, || {
        assert_eq!(deprecation::phase(&env), DeprecationPhase::Sunset);
        assert_eq!(
            deprecation::ensure_not_sunset(&env),
            Err(WillError::ContractSunset)
        );
        assert_eq!(deprecation::cancel(&env), Err(WillError::ContractSunset));
    });
}

#[test]
fn sunset_needs_the_minimum_notice_and_cannot_be_pulled_forward() {
    let env = Env::default();
    let host = setup(&env);
    env.as_contract(&host, || {
        assert_eq!(
            deprecation::announce(
                &env,
                1_004_000,
                T0 + MIN_NOTICE_SECONDS - 1,
                None,
                guide(&env)
            ),
            Err(WillError::InvalidMigrationTarget)
        );
        deprecation::announce(
            &env,
            1_004_000,
            T0 + 2 * MIN_NOTICE_SECONDS,
            None,
            guide(&env),
        )
        .unwrap();
    });
    // Later re-announcements are measured from the first announcement.
    env.ledger()
        .with_mut(|l| l.timestamp = T0 + MIN_NOTICE_SECONDS / 2);
    env.as_contract(&host, || {
        assert_eq!(
            deprecation::announce(&env, 1_004_000, T0 + MIN_NOTICE_SECONDS, None, guide(&env))
                .unwrap()
                .announced_at,
            T0
        );
        assert_eq!(
            deprecation::announce(
                &env,
                1_004_000,
                T0 + MIN_NOTICE_SECONDS - 1,
                None,
                guide(&env)
            ),
            Err(WillError::InvalidMigrationTarget)
        );
    });
}

#[test]
fn notice_can_be_withdrawn_before_sunset() {
    let env = Env::default();
    let host = setup(&env);
    env.as_contract(&host, || {
        deprecation::announce(&env, 1_004_000, T0 + MIN_NOTICE_SECONDS, None, guide(&env)).unwrap();
        deprecation::cancel(&env).unwrap();
        assert_eq!(deprecation::phase(&env), DeprecationPhase::Active);
        assert!(deprecation::notice(&env).is_none());
    });
}
