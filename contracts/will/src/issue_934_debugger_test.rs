#![cfg(test)]

//! Tests for execution tracing and variable inspection (#934).

use soroban_sdk::{symbol_short, Env};

use crate::{
    contract_debugger::{
        clear_breakpoint, clear_trace, get_trace, inspect_variable, is_breakpoint_set, record_step,
        record_variable, set_breakpoint,
    },
    WillContract,
};

#[test]
fn breakpoints_can_be_set_and_cleared() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let label = symbol_short!("bp1");

    env.as_contract(&contract_id, || {
        assert!(!is_breakpoint_set(&env, label.clone()));
        set_breakpoint(&env, label.clone());
        assert!(is_breakpoint_set(&env, label.clone()));
        clear_breakpoint(&env, label.clone());
        assert!(!is_breakpoint_set(&env, label));
    });
}

#[test]
fn step_execution_trace_is_ordered() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());

    env.as_contract(&contract_id, || {
        record_step(&env, symbol_short!("step1"));
        record_step(&env, symbol_short!("step2"));

        let trace = get_trace(&env);
        assert_eq!(trace.len(), 2);
        assert_eq!(trace.get(0), Some(symbol_short!("step1")));
        assert_eq!(trace.get(1), Some(symbol_short!("step2")));

        clear_trace(&env);
        assert!(get_trace(&env).is_empty());
    });
}

#[test]
fn variable_inspection_returns_the_last_recorded_value() {
    let env = Env::default();
    let contract_id = env.register(WillContract, ());
    let label = symbol_short!("balance");

    env.as_contract(&contract_id, || {
        assert_eq!(inspect_variable(&env, label.clone()), None);
        record_variable(&env, label.clone(), 100);
        assert_eq!(inspect_variable(&env, label.clone()), Some(100));
        record_variable(&env, label.clone(), 200);
        assert_eq!(inspect_variable(&env, label), Some(200));
    });
}
