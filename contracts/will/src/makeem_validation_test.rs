#![cfg(test)]

//! Tests for issue #915: validation framework (`will_validation`).

use soroban_sdk::{testutils::Address as _, vec, Address, Env, Vec};

use crate::will_validation::{MkRule, MK_TOTAL_BPS};
use crate::{
    Allocation, Beneficiary, WillContract, WillContractClient, MAX_BENEFICIARIES,
    MAX_KEEPER_BOUNTY_BPS, MAX_PERIOD_DAYS, MAX_TOKENS,
};

fn ben(env: &Env, bps: u32) -> Beneficiary {
    Beneficiary {
        address: Address::generate(env),
        allocation: Allocation::Percentage(bps),
    }
}

fn run(
    env: &Env,
    tokens: Vec<(Address, i128)>,
    bens: Vec<Beneficiary>,
    checkin: u64,
    grace: u64,
    bounty: Option<u32>,
) -> Vec<MkRule> {
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(env, &id);
    c.mk_validate_will_params(
        &tokens,
        &bens,
        &checkin,
        &grace,
        &Vec::new(env),
        &0,
        &bounty,
    )
}

fn good_tokens(env: &Env) -> Vec<(Address, i128)> {
    vec![env, (Address::generate(env), 100_i128)]
}

#[test]
fn validation_valid_params_have_no_violations() {
    let env = Env::default();
    let out = run(
        &env,
        good_tokens(&env),
        vec![&env, ben(&env, 10_000)],
        90,
        7,
        None,
    );
    assert!(out.is_empty());
}

#[test]
fn validation_percentage_sum_must_be_10000() {
    let env = Env::default();
    let b = vec![&env, ben(&env, 6_000), ben(&env, 3_000)];
    let out = run(&env, good_tokens(&env), b, 90, 7, None);
    assert!(out.contains(MkRule::PercentageSumNot10000));
    assert_eq!(MK_TOTAL_BPS, 10_000);
}

#[test]
fn validation_empty_and_duplicate_beneficiaries() {
    let env = Env::default();
    let out = run(&env, good_tokens(&env), Vec::new(&env), 90, 7, None);
    assert!(out.contains(MkRule::NoBeneficiaries));
    let a = Address::generate(&env);
    let dup = vec![
        &env,
        Beneficiary {
            address: a.clone(),
            allocation: Allocation::Percentage(5_000),
        },
        Beneficiary {
            address: a,
            allocation: Allocation::Percentage(5_000),
        },
    ];
    let out = run(&env, good_tokens(&env), dup, 90, 7, None);
    assert!(out.contains(MkRule::DuplicateBeneficiary));
}

#[test]
fn validation_too_many_beneficiaries_uses_crate_constant() {
    let env = Env::default();
    let mut b = Vec::new(&env);
    for _ in 0..(MAX_BENEFICIARIES + 1) {
        b.push_back(ben(&env, 100));
    }
    let out = run(&env, good_tokens(&env), b, 90, 7, None);
    assert!(out.contains(MkRule::TooManyBeneficiaries));
}

#[test]
fn validation_token_rules() {
    let env = Env::default();
    let b = vec![&env, ben(&env, 10_000)];
    let out = run(&env, Vec::new(&env), b.clone(), 90, 7, None);
    assert!(out.contains(MkRule::NoTokens));
    let t = Address::generate(&env);
    let bad = vec![&env, (t.clone(), 0_i128), (t, 5_i128)];
    let out = run(&env, bad, b.clone(), 90, 7, None);
    assert!(out.contains(MkRule::DuplicateToken));
    assert!(out.contains(MkRule::TokenAmountNotPositive));
    let mut many = Vec::new(&env);
    for _ in 0..(MAX_TOKENS + 1) {
        many.push_back((Address::generate(&env), 1_i128));
    }
    let out = run(&env, many, b, 90, 7, None);
    assert!(out.contains(MkRule::TooManyTokens));
}

#[test]
fn validation_period_and_bounty_bounds() {
    let env = Env::default();
    let b = vec![&env, ben(&env, 10_000)];
    let out = run(
        &env,
        good_tokens(&env),
        b.clone(),
        0,
        MAX_PERIOD_DAYS + 1,
        None,
    );
    assert!(out.contains(MkRule::CheckinPeriodOutOfRange));
    assert!(out.contains(MkRule::GracePeriodOutOfRange));
    let out = run(
        &env,
        good_tokens(&env),
        b,
        90,
        7,
        Some(MAX_KEEPER_BOUNTY_BPS + 1),
    );
    assert!(out.contains(MkRule::BountyTooHigh));
}

#[test]
fn validation_guardian_threshold_rule() {
    let env = Env::default();
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(&env, &id);
    let b = vec![&env, ben(&env, 10_000)];
    let g = vec![&env, Address::generate(&env)];
    let out = c.mk_validate_will_params(&good_tokens(&env), &b, &90, &7, &g, &2, &None);
    assert!(out.contains(MkRule::ThresholdInvalid));
    let out = c.mk_validate_will_params(&good_tokens(&env), &b, &90, &7, &g, &1, &None);
    assert!(out.is_empty());
}

#[test]
fn validation_assert_panics_on_violation_and_messages_exist() {
    let env = Env::default();
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(&env, &id);
    let b = vec![&env, ben(&env, 1)];
    assert!(c
        .try_mk_assert_valid_params(&good_tokens(&env), &b, &90, &7, &Vec::new(&env), &0, &None)
        .is_err());
    let _ = c.mk_rule_message(&MkRule::PercentageSumNot10000);
}
