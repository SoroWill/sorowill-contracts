//! Execution tracing and variable inspection for debugging (#934).
//!
//! A contract can't actually pause mid-execution and hand control to a
//! human the way a step debugger does — a Soroban invocation runs to
//! completion or aborts. What this module gives instead is the practical
//! on-chain equivalent: named "breakpoint" flags that code can check to
//! decide whether to record extra detail, an append-only step trace, and a
//! way to snapshot named variable values for later inspection — enough to
//! reconstruct what happened during a call after the fact.

use soroban_sdk::{Env, Map, Symbol, Vec};

/// Private storage keys for breakpoints, the step trace, and inspected
/// variables.
#[soroban_sdk::contracttype]
enum DebugKey {
    Breakpoints,
    Trace,
    Variables,
}

/// Enables the named breakpoint.
pub fn set_breakpoint(env: &Env, label: Symbol) {
    let mut flags: Map<Symbol, bool> = env
        .storage()
        .temporary()
        .get(&DebugKey::Breakpoints)
        .unwrap_or(Map::new(env));
    flags.set(label, true);
    env.storage()
        .temporary()
        .set(&DebugKey::Breakpoints, &flags);
}

/// Disables the named breakpoint.
pub fn clear_breakpoint(env: &Env, label: Symbol) {
    let mut flags: Map<Symbol, bool> = env
        .storage()
        .temporary()
        .get(&DebugKey::Breakpoints)
        .unwrap_or(Map::new(env));
    flags.remove(label);
    env.storage()
        .temporary()
        .set(&DebugKey::Breakpoints, &flags);
}

/// `true` iff the named breakpoint is currently set.
pub fn is_breakpoint_set(env: &Env, label: Symbol) -> bool {
    let flags: Map<Symbol, bool> = env
        .storage()
        .temporary()
        .get(&DebugKey::Breakpoints)
        .unwrap_or(Map::new(env));
    flags.get(label).unwrap_or(false)
}

/// Appends `label` to the step-execution trace, simulating a debugger's
/// "step" log: an ordered record of named points reached during execution.
pub fn record_step(env: &Env, label: Symbol) {
    let mut trace: Vec<Symbol> = env
        .storage()
        .temporary()
        .get(&DebugKey::Trace)
        .unwrap_or(Vec::new(env));
    trace.push_back(label);
    env.storage().temporary().set(&DebugKey::Trace, &trace);
}

/// Returns the full step trace recorded so far, in order.
pub fn get_trace(env: &Env) -> Vec<Symbol> {
    env.storage()
        .temporary()
        .get(&DebugKey::Trace)
        .unwrap_or(Vec::new(env))
}

/// Clears the step trace, e.g. at the start of a new debugging session.
pub fn clear_trace(env: &Env) {
    env.storage().temporary().remove(&DebugKey::Trace);
}

/// Records `value` under `label` for later inspection via
/// [`inspect_variable`] — a snapshot of a value at the point this was
/// called, the on-chain analogue of inspecting a variable while paused at
/// a breakpoint.
pub fn record_variable(env: &Env, label: Symbol, value: i128) {
    let mut vars: Map<Symbol, i128> = env
        .storage()
        .temporary()
        .get(&DebugKey::Variables)
        .unwrap_or(Map::new(env));
    vars.set(label, value);
    env.storage().temporary().set(&DebugKey::Variables, &vars);
}

/// Returns the most recently recorded value for `label`, if any.
pub fn inspect_variable(env: &Env, label: Symbol) -> Option<i128> {
    let vars: Map<Symbol, i128> = env
        .storage()
        .temporary()
        .get(&DebugKey::Variables)
        .unwrap_or(Map::new(env));
    vars.get(label)
}
