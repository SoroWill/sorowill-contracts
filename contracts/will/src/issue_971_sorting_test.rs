#![cfg(test)]

//! Acceptance tests for multi-field sorting (#971): criteria application,
//! reverse sorting, determinism, and a full-page sort.

use core::cmp::Ordering;

use soroban_sdk::{testutils::Address as _, vec, Address, Env, Map, Vec};

use crate::contract_sorting::{
    ascending, compare_wills, descending, field_value, sort_will_ids, sort_wills, SortField,
    SortSpec,
};
use crate::storage;
use crate::types::{Allocation, Beneficiary, Guardian, GuardianConsent, Will, WillStatus};

/// Builds an in-memory [`Will`] with the fields the sort criteria read,
/// filling the remaining struct fields with fixed neutrals.
fn make_will(
    env: &Env,
    id: u64,
    balance: i128,
    period: u64,
    last_checkin: u64,
    status: WillStatus,
    beneficiary_count: u32,
    guardian_count: u32,
) -> Will {
    let token = Address::generate(env);

    let mut beneficiaries = Vec::new(env);
    for _ in 0..beneficiary_count {
        beneficiaries.push_back(Beneficiary {
            address: Address::generate(env),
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

    let mut balances = Map::new(env);
    balances.set(token.clone(), balance);

    Will {
        id,
        owner: Address::generate(env),
        balances,
        token,
        is_native: false,
        balance,
        beneficiaries,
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

fn specs(env: &Env, items: &[SortSpec]) -> Vec<SortSpec> {
    let mut out = Vec::new(env);
    for item in items {
        out.push_back(*item);
    }
    out
}

#[test]
fn primary_field_orders_and_secondary_field_breaks_ties() {
    let env = Env::default();
    let low = make_will(&env, 2, 100, 30, 50, WillStatus::Active, 1, 0);
    let high = make_will(&env, 3, 300, 10, 90, WillStatus::Active, 1, 0);
    let tie_low_id = make_will(&env, 1, 100, 20, 70, WillStatus::Active, 1, 0);

    let wills = vec![&env, low.clone(), high.clone(), tie_low_id.clone()];
    let criteria = specs(
        &env,
        &[ascending(SortField::Balance), ascending(SortField::WillId)],
    );

    let sorted = sort_wills(&env, &wills, &criteria);
    assert_eq!(sorted.len(), 3);
    assert_eq!(sorted.get(0).unwrap().id, 1);
    assert_eq!(sorted.get(1).unwrap().id, 2);
    assert_eq!(sorted.get(2).unwrap().id, 3);

    // The comparator exposes the same decision without sorting anything.
    assert_eq!(compare_wills(&high, &low, &criteria), Ordering::Greater);
    assert_eq!(
        compare_wills(&tie_low_id, &low, &criteria),
        Ordering::Less,
        "equal balances fall through to the next criterion"
    );

    let ids = sort_will_ids(&env, &wills, &criteria);
    assert_eq!(ids.get(0), Some(1));
    assert_eq!(ids.get(2), Some(3));
}

#[test]
fn per_field_reverse_sorting_flips_only_that_field() {
    let env = Env::default();
    let a = make_will(&env, 1, 100, 30, 50, WillStatus::Active, 1, 0);
    let b = make_will(&env, 2, 200, 10, 90, WillStatus::Active, 1, 0);
    let c = make_will(&env, 3, 200, 20, 70, WillStatus::Active, 1, 0);

    let wills = vec![&env, a.clone(), b.clone(), c.clone()];

    // Balance descending, then id ascending: the two balance-200 wills (b,
    // c) sort before the balance-100 one (a), and b precedes c because they
    // tie on balance and the ascending id tie-break is unchanged by the
    // balance reversal.
    let criteria = specs(
        &env,
        &[descending(SortField::Balance), ascending(SortField::WillId)],
    );
    let sorted = sort_wills(&env, &wills, &criteria);
    assert_eq!(sorted.get(0).unwrap().id, 2);
    assert_eq!(sorted.get(1).unwrap().id, 3);
    assert_eq!(sorted.get(2).unwrap().id, 1);

    // Reversing the tie-break too flips the equal-balance pair.
    let both_desc = specs(
        &env,
        &[
            descending(SortField::Balance),
            descending(SortField::WillId),
        ],
    );
    let sorted = sort_wills(&env, &wills, &both_desc);
    assert_eq!(sorted.get(0).unwrap().id, 3);
    assert_eq!(sorted.get(1).unwrap().id, 2);
    assert_eq!(sorted.get(2).unwrap().id, 1);

    assert_eq!(compare_wills(&b, &a, &criteria), Ordering::Less);
}

#[test]
fn every_field_can_drive_the_order() {
    let env = Env::default();
    let mut small = make_will(&env, 1, 100, 10, 10, WillStatus::Cancelled, 1, 0);
    let mut large = make_will(&env, 2, 300, 90, 90, WillStatus::Active, 3, 2);
    small.grace_period_days = 3;
    large.grace_period_days = 9;

    let fields = [
        SortField::WillId,
        SortField::Balance,
        SortField::CheckinPeriodDays,
        SortField::GracePeriodDays,
        SortField::LastCheckin,
        SortField::BeneficiaryCount,
        SortField::GuardianCount,
    ];
    for field in fields {
        // Every non-status field's extracted key must order `small` before
        // `large`, since the sort compares those keys as plain numbers.
        assert!(
            field_value(&small, &field) < field_value(&large, &field),
            "field {:?} did not order small before large",
            field
        );
    }

    // Status ordering follows the lifecycle code, not the enum's PartialEq:
    // an Active will sorts before a Cancelled one.
    assert!(field_value(&small, &SortField::Status) > field_value(&large, &SortField::Status));

    let status_specs = specs(&env, &[ascending(SortField::Status)]);
    let wills = vec![&env, small.clone(), large.clone()];
    let sorted = sort_wills(&env, &wills, &status_specs);
    assert_eq!(sorted.get(0).unwrap().id, 2);
    assert_eq!(sorted.get(1).unwrap().id, 1);
}

#[test]
fn sorting_a_full_page_is_stable_and_correct() {
    let env = Env::default();

    // A page's worth of wills with deliberately interleaved keys: balances
    // alternate so the sort cannot succeed by accident of input order, and
    // every will with an even id shares one balance to exercise the
    // tie-break path across the whole page.
    let mut wills = Vec::new(&env);
    for i in 1..=storage::MAX_PAGE_SIZE {
        let balance = if i % 2 == 0 { 500 } else { (i * 7) as i128 };
        let will = make_will(
            &env,
            i as u64,
            balance,
            (storage::MAX_PAGE_SIZE - i) as u64,
            i as u64,
            WillStatus::Active,
            i % 3,
            i % 2,
        );
        wills.push_back(will);
    }
    assert_eq!(wills.len(), storage::MAX_PAGE_SIZE);

    let criteria = specs(
        &env,
        &[ascending(SortField::Balance), ascending(SortField::WillId)],
    );
    let sorted = sort_wills(&env, &wills, &criteria);

    // Length preserved, primary key monotone non-decreasing.
    assert_eq!(sorted.len(), storage::MAX_PAGE_SIZE);
    for i in 1..sorted.len() {
        assert!(
            sorted.get(i - 1).unwrap().balance <= sorted.get(i).unwrap().balance,
            "balance order broke at index {}",
            i
        );
    }

    // Stability: within the equal-balance run, ids stay ascending — exactly
    // the input order the stable insertion sort guarantees.
    for i in 1..sorted.len() {
        let prev = sorted.get(i - 1).unwrap();
        let cur = sorted.get(i).unwrap();
        if prev.balance == cur.balance {
            assert!(prev.id < cur.id);
        }
    }

    // The input vector is untouched: sorting returns a copy.
    assert_eq!(wills.get(0).unwrap().id, 1);
}
