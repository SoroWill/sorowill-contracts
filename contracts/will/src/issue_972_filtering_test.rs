#![cfg(test)]

//! Acceptance tests for compound will filtering (#972): filter operators,
//! complex AND/OR combinations, performance-shaped single-pass behaviour,
//! and storage-backed id filtering.

use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, Env, Map, Vec,
};

use crate::contract_filtering::{
    field_value, filter_ids, filter_wills, matches_filter, matches_numeric, FilterField, FilterOp,
    NumericFilter, WillFilter,
};
use crate::types::{Allocation, Beneficiary, Guardian, GuardianConsent, Will, WillStatus};
use crate::{WillContract, WillContractClient};

/// Builds an in-memory [`Will`] with the fields the filter predicates read;
/// see the sorting tests' twin helper for the fixed neutrals.
fn make_will(
    env: &Env,
    id: u64,
    owner: Address,
    token: Address,
    balance: i128,
    period: u64,
    last_checkin: u64,
    status: WillStatus,
    beneficiaries: Vec<Address>,
    guardian_count: u32,
) -> Will {
    let mut balances = Map::new(env);
    balances.set(token.clone(), balance);

    let mut beneficiary_entries = Vec::new(env);
    for address in beneficiaries.iter() {
        beneficiary_entries.push_back(Beneficiary {
            address,
            allocation: Allocation::FixedAmount(1),
        });
    }

    let mut guardians = Vec::new(env);
    for _ in 0..guardian_count {
        guardians.push_back(Guardian {
            address: Address::generate(env),
            weight: 1,
            consent: GuardianConsent::Accepted,
        });
    }

    Will {
        id,
        owner,
        balances,
        token,
        is_native: false,
        balance,
        beneficiaries: beneficiary_entries,
        hashed_beneficiaries: Vec::new(env),
        checkin_period_days: period,
        grace_period_days: 7,
        last_checkin,
        trigger_time: None,
        confirmation_deadline: None,
        status,
        guardians,
        guardian_vote_weight: 0,
        guardian_votes: 0,
        guardian_cancel_vote_weight: 0,
        guardian_cancel_votes: 0,
        guardian_threshold: 0,
        guardian_list_updated_at: 0,
        schema_version: 1,
        keeper_bounty_bps: 0,
        delegate: None,
        triggered_beneficiaries: None,
    }
}

fn numeric(env: &Env, items: &[NumericFilter]) -> Vec<NumericFilter> {
    let mut out = Vec::new(env);
    for item in items {
        out.push_back(*item);
    }
    out
}

#[test]
fn every_operator_evaluates_its_comparison_correctly() {
    let env = Env::default();
    let token = Address::generate(&env);
    let will = make_will(
        &env,
        1,
        Address::generate(&env),
        token,
        100,
        30,
        500,
        WillStatus::Active,
        vec![&env],
        2,
    );

    let ops = [
        (FilterOp::Equal, 100, true),
        (FilterOp::Equal, 200, false),
        (FilterOp::NotEqual, 200, true),
        (FilterOp::NotEqual, 100, false),
        (FilterOp::GreaterThan, 99, true),
        (FilterOp::GreaterThan, 100, false),
        (FilterOp::GreaterThanOrEqual, 100, true),
        (FilterOp::GreaterThanOrEqual, 101, false),
        (FilterOp::LessThan, 101, true),
        (FilterOp::LessThan, 100, false),
        (FilterOp::LessThanOrEqual, 100, true),
        (FilterOp::LessThanOrEqual, 99, false),
    ];

    for (op, value, expected) in ops {
        let filter = NumericFilter {
            field: FilterField::Balance,
            op,
            value,
        };
        assert_eq!(matches_numeric(&will, &filter), expected, "op {:?}", op);
    }

    // Field extraction covers every filterable field.
    assert_eq!(field_value(&will, &FilterField::Balance), 100);
    assert_eq!(field_value(&will, &FilterField::CheckinPeriodDays), 30);
    assert_eq!(field_value(&will, &FilterField::GracePeriodDays), 7);
    assert_eq!(field_value(&will, &FilterField::LastCheckin), 500);
    assert_eq!(field_value(&will, &FilterField::Status), 1);
    assert_eq!(field_value(&will, &FilterField::BeneficiaryCount), 0);
    assert_eq!(field_value(&will, &FilterField::GuardianCount), 2);
    assert_eq!(field_value(&will, &FilterField::TokenCount), 1);
}

#[test]
fn dimensional_criteria_all_have_to_match() {
    let env = Env::default();
    let owner = Address::generate(&env);
    let other = Address::generate(&env);
    let token = Address::generate(&env);
    let other_token = Address::generate(&env);
    let named = Address::generate(&env);

    let will = make_will(
        &env,
        1,
        owner.clone(),
        token.clone(),
        100,
        30,
        500,
        WillStatus::Active,
        vec![&env, named.clone()],
        0,
    );

    let base = WillFilter {
        owner: None,
        beneficiary: None,
        token: None,
        status: crate::types::OptionalWillStatus::None,
        numeric: Vec::new(&env),
        match_all_numeric: true,
    };

    assert!(matches_filter(&will, &base));

    let mut owner_only = base.clone();
    owner_only.owner = Some(owner.clone());
    assert!(matches_filter(&will, &owner_only));

    let mut wrong_owner = base.clone();
    wrong_owner.owner = Some(other.clone());
    assert!(!matches_filter(&will, &wrong_owner));

    let mut beneficiary_only = base.clone();
    beneficiary_only.beneficiary = Some(named.clone());
    assert!(matches_filter(&will, &beneficiary_only));

    let mut unnamed_beneficiary = base.clone();
    unnamed_beneficiary.beneficiary = Some(other.clone());
    assert!(!matches_filter(&will, &unnamed_beneficiary));

    let mut token_only = base.clone();
    token_only.token = Some(token.clone());
    assert!(matches_filter(&will, &token_only));

    let mut wrong_token = base.clone();
    wrong_token.token = Some(other_token.clone());
    assert!(!matches_filter(&will, &wrong_token));

    let mut status_only = base.clone();
    status_only.status = crate::types::OptionalWillStatus::Some(WillStatus::Active);
    assert!(matches_filter(&will, &status_only));

    let mut wrong_status = base.clone();
    wrong_status.status = crate::types::OptionalWillStatus::Some(WillStatus::Released);
    assert!(!matches_filter(&will, &wrong_status));

    // Two supplied dimensions conjoin: owner right, token wrong, no match.
    let mut both = base.clone();
    both.owner = Some(owner);
    both.token = Some(other_token);
    assert!(!matches_filter(&will, &both));
}

#[test]
fn complex_filters_support_both_conjunction_and_disjunction() {
    let env = Env::default();
    let token = Address::generate(&env);

    let small = make_will(
        &env,
        1,
        Address::generate(&env),
        token.clone(),
        100,
        30,
        100,
        WillStatus::Active,
        vec![&env, Address::generate(&env)],
        0,
    );
    let mid = make_will(
        &env,
        2,
        Address::generate(&env),
        token.clone(),
        200,
        60,
        200,
        WillStatus::Active,
        vec![&env, Address::generate(&env)],
        1,
    );
    let large = make_will(
        &env,
        3,
        Address::generate(&env),
        token.clone(),
        300,
        90,
        300,
        WillStatus::Triggered,
        vec![&env, Address::generate(&env), Address::generate(&env)],
        2,
    );

    let balance_gte = NumericFilter {
        field: FilterField::Balance,
        op: FilterOp::GreaterThanOrEqual,
        value: 200,
    };
    let two_beneficiaries = NumericFilter {
        field: FilterField::BeneficiaryCount,
        op: FilterOp::Equal,
        value: 2,
    };

    // AND of both predicates: only the large will satisfies them together.
    let conjunctive = WillFilter {
        owner: None,
        beneficiary: None,
        token: Some(token.clone()),
        status: crate::types::OptionalWillStatus::None,
        numeric: numeric(&env, &[balance_gte, two_beneficiaries]),
        match_all_numeric: true,
    };
    let kept = filter_wills(
        &env,
        &vec![&env, small.clone(), mid.clone(), large.clone()],
        &conjunctive,
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept.get(0).unwrap().id, 3);

    // OR of the same predicates: mid and large both qualify.
    let disjunctive = WillFilter {
        owner: None,
        beneficiary: None,
        token: Some(token.clone()),
        status: crate::types::OptionalWillStatus::None,
        numeric: numeric(&env, &[balance_gte, two_beneficiaries]),
        match_all_numeric: false,
    };
    let kept = filter_wills(
        &env,
        &vec![&env, small.clone(), mid.clone(), large.clone()],
        &disjunctive,
    );
    assert_eq!(kept.len(), 2);
    assert_eq!(kept.get(0).unwrap().id, 2);
    assert_eq!(kept.get(1).unwrap().id, 3);

    // Dimensions conjoin with the numeric block regardless of its mode.
    let triggered_only = WillFilter {
        owner: None,
        beneficiary: None,
        token: None,
        status: crate::types::OptionalWillStatus::Some(WillStatus::Triggered),
        numeric: numeric(&env, &[balance_gte, two_beneficiaries]),
        match_all_numeric: false,
    };
    let kept = filter_wills(
        &env,
        &vec![&env, small.clone(), mid.clone(), large.clone()],
        &triggered_only,
    );
    assert_eq!(kept.len(), 1);
    assert_eq!(kept.get(0).unwrap().id, 3);
}

#[test]
fn filtering_a_full_page_is_one_pass_and_order_preserving() {
    let env = Env::default();
    let token = Address::generate(&env);

    let mut wills = Vec::new(&env);
    for i in 1..=crate::storage::MAX_PAGE_SIZE {
        let balance = (i as i128) * 10;
        let will = make_will(
            &env,
            i as u64,
            Address::generate(&env),
            token.clone(),
            balance,
            30,
            i as u64,
            WillStatus::Active,
            vec![&env, Address::generate(&env)],
            if i % 2 == 0 { 1 } else { 0 },
        );
        wills.push_back(will);
    }

    // A range filter over the whole page: every third will passes.
    let filter = WillFilter {
        owner: None,
        beneficiary: None,
        token: Some(token),
        status: crate::types::OptionalWillStatus::Some(WillStatus::Active),
        numeric: numeric(
            &env,
            &[
                NumericFilter {
                    field: FilterField::Balance,
                    op: FilterOp::GreaterThan,
                    value: 100,
                },
                NumericFilter {
                    field: FilterField::Balance,
                    op: FilterOp::LessThan,
                    value: 200,
                },
            ],
        ),
        match_all_numeric: true,
    };

    let kept = filter_wills(&env, &wills, &filter);
    // Balances run 10,20,...,500 by id, so the open range (100,200) keeps
    // exactly the nine wills whose balances are 110 through 190.
    assert_eq!(kept.len(), 9);

    // Output preserves input (ascending-id) order, so pagination cursors
    // derived from the last kept id stay valid.
    let mut previous = 0;
    for will in kept.iter() {
        assert!(will.id > previous);
        previous = will.id;
    }

    // The input vector is untouched.
    assert_eq!(wills.len(), crate::storage::MAX_PAGE_SIZE);
}

#[test]
fn filter_ids_loads_candidates_lazily_from_storage() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);

    let admin = Address::generate(&env);
    let owner = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &1_000_000);

    let contract_id = env.register(WillContract, ());
    let client = WillContractClient::new(&env, &contract_id);

    let first = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 100_i128)],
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
    let second = client.create_will(
        &owner,
        &vec![&env, (token.clone(), 300_i128)],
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

    env.as_contract(&contract_id, || {
        let mut ids = Vec::new(&env);
        ids.push_back(first);
        ids.push_back(second);
        // An allocated-but-missing id is skipped, not propagated as an
        // error, so archival races cannot break a filtering page.
        ids.push_back(999);

        let filter = WillFilter {
            owner: None,
            beneficiary: None,
            token: Some(token.clone()),
            status: crate::types::OptionalWillStatus::Some(WillStatus::Active),
            numeric: numeric(
                &env,
                &[NumericFilter {
                    field: FilterField::Balance,
                    op: FilterOp::GreaterThanOrEqual,
                    value: 300,
                }],
            ),
            match_all_numeric: true,
        };

        let kept = filter_ids(&env, &ids, &filter);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept.get(0).unwrap().id, second);
    });
}
