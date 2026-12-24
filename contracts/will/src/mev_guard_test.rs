#![cfg(test)]
//! Tests for MEV protection (#866).

use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger},
    Address, Env,
};

use crate::errors::WillError;
use crate::mev_guard::{check_deadline, check_min_out, check_slippage, observe};

#[contract]
struct MevHost;

#[contractimpl]
impl MevHost {}

#[test]
fn slippage_bound_is_enforced() {
    // 1 % of 10_000 is 100, so 9_900 is the floor.
    assert_eq!(check_slippage(10_000, 9_900, 100), Ok(()));
    assert_eq!(
        check_slippage(10_000, 9_899, 100),
        Err(WillError::SlippageExceeded)
    );
    assert_eq!(
        check_slippage(10_000, 10_500, 0),
        Ok(()),
        "better than quoted is fine"
    );
    assert_eq!(
        check_slippage(10_000, 9_999, 0),
        Err(WillError::SlippageExceeded)
    );
    assert_eq!(check_slippage(0, 0, 100), Err(WillError::ZeroAmount));
    assert_eq!(
        check_slippage(i128::MAX, 0, 100),
        Err(WillError::SlippageExceeded)
    );
}

#[test]
fn min_out_and_deadline_protect_the_price() {
    let env = Env::default();
    env.ledger().set_timestamp(1_000);
    assert_eq!(check_min_out(50, 50), Ok(()));
    assert_eq!(check_min_out(49, 50), Err(WillError::SlippageExceeded));
    assert_eq!(check_deadline(&env, 0), Ok(()), "0 means no deadline");
    assert_eq!(check_deadline(&env, 1_001), Ok(()));
    assert_eq!(check_deadline(&env, 1_000), Err(WillError::TxExpired));
}

#[test]
fn a_second_actor_in_the_same_ledger_is_flagged() {
    let env = Env::default();
    env.ledger().set_sequence_number(10);
    let host = env.register(MevHost, ());
    let alice = Address::generate(&env);
    let bot = Address::generate(&env);
    env.as_contract(&host, || {
        assert_eq!(observe(&env, 1, &alice, true), Ok(false));
        assert_eq!(
            observe(&env, 1, &alice, true),
            Ok(false),
            "same actor is fine"
        );
        assert_eq!(observe(&env, 1, &bot, true), Err(WillError::MevSuspected));
        assert_eq!(
            observe(&env, 1, &bot, false),
            Ok(true),
            "non-strict reports only"
        );
        assert_eq!(
            observe(&env, 2, &alice, true),
            Ok(false),
            "other wills are separate"
        );
    });
    env.ledger().set_sequence_number(11);
    env.as_contract(&host, || {
        assert_eq!(
            observe(&env, 1, &alice, true),
            Ok(false),
            "a new ledger starts clean"
        );
    });
}
