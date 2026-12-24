#![cfg(test)]
//! Tests for sandwich protection (#868), the flash-loan guard (#869),
//! recovery keys (#875) and multisig (#876).

use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, Ledger},
    vec, Address, BytesN, Env,
};

use crate::errors::WillError;
use crate::{flash_loan_guard, multisig, recovery_key, sandwich_guard};

#[contract]
struct GuardHost;

#[contractimpl]
impl GuardHost {}

fn setup(env: &Env) -> Address {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    env.ledger().set_sequence_number(100);
    env.register(GuardHost, ())
}

fn next_ledger(env: &Env) {
    env.ledger().with_mut(|l| {
        l.sequence_number += 1;
        l.timestamp += 5;
    });
}

// ---- #868 sandwich protection ----

#[test]
fn stale_nonce_is_rejected() {
    let env = Env::default();
    let host = setup(&env);
    env.as_contract(&host, || {
        assert_eq!(sandwich_guard::check_nonce(&env, 1, 0), Ok(()));
        sandwich_guard::bump_nonce(&env, 1);
        assert_eq!(
            sandwich_guard::check_nonce(&env, 1, 0),
            Err(WillError::StaleWillState)
        );
        assert_eq!(sandwich_guard::check_nonce(&env, 1, 1), Ok(()));
    });
}

#[test]
fn a_b_a_in_one_ledger_is_a_sandwich() {
    let env = Env::default();
    let host = setup(&env);
    let (attacker, victim) = (Address::generate(&env), Address::generate(&env));
    env.as_contract(&host, || {
        assert_eq!(sandwich_guard::record_touch(&env, 1, &attacker), Ok(()));
        assert_eq!(
            sandwich_guard::record_touch(&env, 1, &attacker),
            Ok(()),
            "repeat without interleaving is fine"
        );
        assert_eq!(sandwich_guard::record_touch(&env, 1, &victim), Ok(()));
        assert_eq!(
            sandwich_guard::record_touch(&env, 1, &attacker),
            Err(WillError::SandwichDetected)
        );
        assert_eq!(
            sandwich_guard::record_touch(&env, 2, &attacker),
            Ok(()),
            "per will"
        );
    });
    next_ledger(&env);
    env.as_contract(&host, || {
        assert_eq!(
            sandwich_guard::record_touch(&env, 1, &attacker),
            Ok(()),
            "new ledger"
        );
    });
}

#[test]
fn sandwich_slippage_bound() {
    assert_eq!(sandwich_guard::check_slippage(1_000, 995, 50), Ok(()));
    assert_eq!(
        sandwich_guard::check_slippage(1_000, 994, 50),
        Err(WillError::SlippageExceeded)
    );
    assert_eq!(
        sandwich_guard::check_slippage(0, 0, 50),
        Err(WillError::ZeroAmount)
    );
}

// ---- #869 flash-loan guard ----

#[test]
fn withdrawal_in_the_deposit_ledger_is_blocked() {
    let env = Env::default();
    let host = setup(&env);
    let who = Address::generate(&env);
    env.as_contract(&host, || {
        flash_loan_guard::on_deposit(&env, 1, &who, 1_000).unwrap();
        assert_eq!(
            flash_loan_guard::check_withdrawal(&env, 1, &who, 1_000),
            Err(WillError::FlashLoanBlocked)
        );
    });
    next_ledger(&env);
    env.as_contract(&host, || {
        assert_eq!(
            flash_loan_guard::check_withdrawal(&env, 1, &who, 1_001),
            Err(WillError::FlashLoanBlocked),
            "above settled"
        );
        assert_eq!(
            flash_loan_guard::check_withdrawal(&env, 1, &who, 600),
            Ok(())
        );
        assert_eq!(flash_loan_guard::state(&env, 1, &who).settled, 400);
    });
}

#[test]
fn flash_loan_requests_are_validated() {
    let env = Env::default();
    let host = setup(&env);
    let who = Address::generate(&env);
    env.as_contract(&host, || {
        assert_eq!(
            flash_loan_guard::on_deposit(&env, 1, &who, 0),
            Err(WillError::ZeroAmount)
        );
        assert_eq!(
            flash_loan_guard::check_withdrawal(&env, 1, &who, -1),
            Err(WillError::ZeroAmount)
        );
        assert_eq!(
            flash_loan_guard::check_withdrawal(&env, 1, &who, 1),
            Err(WillError::FlashLoanBlocked)
        );
    });
}

// ---- #875 recovery key ----

#[test]
fn recovery_with_the_secret_after_the_delay_hands_over_ownership() {
    let env = Env::default();
    let host = setup(&env);
    let (owner, new_owner) = (Address::generate(&env), Address::generate(&env));
    let secret = env.as_contract(&host, || recovery_key::generate_secret(&env));
    env.as_contract(&host, || {
        let c = recovery_key::commitment(&env, 1, &secret);
        recovery_key::set_recovery_key(&env, 1, &owner, c);
        assert!(recovery_key::has_recovery_key(&env, 1));
    });
    env.as_contract(&host, || {
        let wrong = BytesN::from_array(&env, &[0u8; 32]);
        assert_eq!(
            recovery_key::start_recovery(&env, 1, &new_owner, &wrong),
            Err(WillError::InvalidRecoveryKey)
        );
    });
    env.as_contract(&host, || {
        recovery_key::start_recovery(&env, 1, &new_owner, &secret).unwrap();
        assert_eq!(
            recovery_key::complete_recovery(&env, 1),
            Err(WillError::RecoveryNotReady)
        );
    });
    env.ledger()
        .with_mut(|l| l.timestamp += recovery_key::RECOVERY_DELAY_SECONDS);
    env.as_contract(&host, || {
        assert_eq!(
            recovery_key::complete_recovery(&env, 1),
            Ok(new_owner.clone())
        );
        assert!(!recovery_key::has_recovery_key(&env, 1), "single use");
    });
    env.as_contract(&host, || {
        assert_eq!(
            recovery_key::start_recovery(&env, 1, &new_owner, &secret),
            Err(WillError::RecoveryKeyNotSet)
        );
    });
}

#[test]
fn owner_can_cancel_a_recovery_and_keys_are_per_will() {
    let env = Env::default();
    let host = setup(&env);
    let (owner, thief) = (Address::generate(&env), Address::generate(&env));
    let secret = BytesN::from_array(&env, &[9u8; 32]);
    env.as_contract(&host, || {
        let c = recovery_key::commitment(&env, 1, &secret);
        recovery_key::set_recovery_key(&env, 1, &owner, c);
    });
    env.as_contract(&host, || {
        // The same secret is not valid for another will.
        assert_eq!(
            recovery_key::start_recovery(&env, 2, &thief, &secret),
            Err(WillError::RecoveryKeyNotSet)
        );
    });
    env.as_contract(&host, || {
        recovery_key::start_recovery(&env, 1, &thief, &secret).unwrap();
    });
    env.as_contract(&host, || {
        recovery_key::cancel_recovery(&env, 1, &owner);
        assert!(recovery_key::pending(&env, 1).is_none());
        assert_eq!(
            recovery_key::complete_recovery(&env, 1),
            Err(WillError::RecoveryKeyNotSet)
        );
    });
}

// ---- #876 multisig ----

#[test]
fn operation_executes_only_at_quorum_and_only_once() {
    let env = Env::default();
    let host = setup(&env);
    let (a, b, c) = (
        Address::generate(&env),
        Address::generate(&env),
        Address::generate(&env),
    );
    let op = BytesN::from_array(&env, &[1u8; 32]);
    let id = env.as_contract(&host, || {
        multisig::configure(&env, 1, vec![&env, a.clone(), b.clone(), c.clone()], 2).unwrap();
        multisig::propose(&env, 1, &a, op.clone()).unwrap()
    });
    env.as_contract(&host, || {
        assert_eq!(
            multisig::execute(&env, 1, id, &op),
            Err(WillError::MultisigQuorumNotMet)
        );
        assert_eq!(
            multisig::approve(&env, 1, id, &a),
            Err(WillError::AlreadyVoted)
        );
    });
    env.as_contract(&host, || {
        assert_eq!(multisig::approve(&env, 1, id, &b), Ok(2));
    });
    env.as_contract(&host, || {
        let other = BytesN::from_array(&env, &[2u8; 32]);
        assert_eq!(
            multisig::execute(&env, 1, id, &other),
            Err(WillError::MultisigOpNotFound),
            "hash-bound"
        );
        assert_eq!(multisig::execute(&env, 1, id, &op), Ok(()));
        assert_eq!(
            multisig::execute(&env, 1, id, &op),
            Err(WillError::MultisigOpNotFound),
            "single use"
        );
    });
}

#[test]
fn multisig_config_and_signers_are_enforced() {
    let env = Env::default();
    let host = setup(&env);
    let (a, b, outsider) = (
        Address::generate(&env),
        Address::generate(&env),
        Address::generate(&env),
    );
    let op = BytesN::from_array(&env, &[1u8; 32]);
    env.as_contract(&host, || {
        assert_eq!(
            multisig::configure(&env, 1, vec![&env, a.clone()], 0),
            Err(WillError::InvalidMultisigConfig)
        );
        assert_eq!(
            multisig::configure(&env, 1, vec![&env, a.clone()], 2),
            Err(WillError::InvalidMultisigConfig)
        );
        assert_eq!(
            multisig::configure(&env, 1, vec![&env, a.clone(), a.clone()], 1),
            Err(WillError::InvalidMultisigConfig)
        );
        multisig::configure(&env, 1, vec![&env, a.clone(), b.clone()], 2).unwrap();
    });
    let id = env.as_contract(&host, || {
        assert_eq!(
            multisig::propose(&env, 1, &outsider, op.clone()),
            Err(WillError::NotMultisigSigner)
        );
        multisig::propose(&env, 1, &a, op.clone()).unwrap()
    });
    // Reconfiguring invalidates open operations.
    env.as_contract(&host, || {
        multisig::configure(&env, 1, vec![&env, a.clone(), b.clone()], 1).unwrap();
        assert_eq!(
            multisig::approve(&env, 1, id, &b),
            Err(WillError::MultisigOpNotFound)
        );
        assert_eq!(
            multisig::execute(&env, 1, id, &op),
            Err(WillError::MultisigOpNotFound)
        );
    });
}
