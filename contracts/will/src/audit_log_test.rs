#![cfg(test)]
//! Tests for the structured audit log (#872).

use soroban_sdk::{
    contract, contractimpl, map, symbol_short,
    testutils::{Address as _, Events, Ledger},
    Address, Env, Map, Symbol,
};

use crate::audit_log::{self, MAX_RECORDS_PER_WILL};
use crate::storage::MAX_PAGE_SIZE;

#[contract]
struct AuditLogHost;

#[contractimpl]
impl AuditLogHost {}

fn setup(env: &Env) -> Address {
    env.ledger().set_timestamp(1_700_000_000);
    env.ledger().set_sequence_number(42);
    env.register(AuditLogHost, ())
}

#[test]
fn record_keeps_context_and_emits_an_event() {
    let env = Env::default();
    let host = setup(&env);
    let owner = Address::generate(&env);
    let beneficiary = Address::generate(&env);
    env.as_contract(&host, || {
        let context: Map<Symbol, i128> = map![
            &env,
            (symbol_short!("amount"), 500),
            (symbol_short!("bps"), 2_500)
        ];
        let seq = audit_log::record(
            &env,
            7,
            Some(owner.clone()),
            symbol_short!("add_ben"),
            Some(beneficiary.clone()),
            context.clone(),
        );
        assert_eq!(seq, 1);
        assert_eq!(env.events().all().events().len(), 1, "one audit event");

        let entry = audit_log::get(&env, seq).unwrap();
        assert_eq!(entry.will_id, 7);
        assert_eq!(entry.timestamp, 1_700_000_000);
        assert_eq!(entry.ledger, 42);
        assert_eq!(entry.actor, Some(owner));
        assert_eq!(entry.action, symbol_short!("add_ben"));
        assert_eq!(entry.counterparty, Some(beneficiary));
        assert_eq!(entry.context, context);
    });
}

#[test]
fn queries_page_and_filter_per_will() {
    let env = Env::default();
    let host = setup(&env);
    let owner = Address::generate(&env);
    let keeper = Address::generate(&env);
    env.as_contract(&host, || {
        let empty = || Map::new(&env);
        audit_log::record(
            &env,
            1,
            Some(owner.clone()),
            symbol_short!("create"),
            None,
            empty(),
        );
        audit_log::record(
            &env,
            2,
            Some(owner.clone()),
            symbol_short!("create"),
            None,
            empty(),
        );
        audit_log::record(
            &env,
            1,
            Some(owner.clone()),
            symbol_short!("check_in"),
            None,
            empty(),
        );
        audit_log::record(
            &env,
            1,
            Some(keeper.clone()),
            symbol_short!("trigger"),
            None,
            empty(),
        );
        audit_log::record(&env, 1, None, symbol_short!("check_in"), None, empty());

        assert_eq!(audit_log::count(&env, 1), 4);
        assert_eq!(audit_log::count(&env, 2), 1);

        let first = audit_log::page(&env, 1, 0, 2);
        assert_eq!(first.len(), 2);
        let next = audit_log::page(&env, 1, first.last().unwrap().seq, 10);
        assert_eq!(next.len(), 2);
        assert!(next.first().unwrap().seq > first.last().unwrap().seq);

        assert_eq!(
            audit_log::by_action(&env, 1, &symbol_short!("check_in"), 0, 10).len(),
            2
        );
        assert_eq!(audit_log::by_actor(&env, 1, &keeper, 0, 10).len(), 1);
        assert_eq!(audit_log::by_actor(&env, 2, &keeper, 0, 10).len(), 0);
    });
}

#[test]
fn storage_is_bounded_per_will_and_pages_are_capped() {
    let env = Env::default();
    let host = setup(&env);
    // One record per invocation, as each entrypoint writes one.
    for _ in 0..MAX_RECORDS_PER_WILL + 5 {
        env.as_contract(&host, || {
            audit_log::record(&env, 1, None, symbol_short!("ping"), None, Map::new(&env));
        });
    }
    env.as_contract(&host, || {
        assert_eq!(audit_log::count(&env, 1), MAX_RECORDS_PER_WILL);
        assert!(audit_log::get(&env, 1).is_none(), "oldest record evicted");
        assert!(audit_log::get(&env, u64::from(MAX_RECORDS_PER_WILL) + 5).is_some());
        assert_eq!(audit_log::page(&env, 1, 0, 1_000).len(), MAX_PAGE_SIZE);
    });
}
