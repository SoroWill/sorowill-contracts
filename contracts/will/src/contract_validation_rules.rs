//! Contract validation rules (#951).
//!
//! A small rule-engine for validating a [`Will`]'s beneficiary list against
//! a fixed set of named rules, independent of the hard-coded checks in
//! [`crate::will_validation`]. [`run_rules`] executes every rule and
//! collects the ones that failed instead of stopping at the first failure,
//! so a caller can report every problem at once.

use soroban_sdk::{contracttype, symbol_short, Env, Symbol, Vec};

use crate::types::{Allocation, Will};

/// A single rule violation: which named rule failed.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleViolation {
    pub rule_name: Symbol,
}

/// Rule: every `Percentage` allocation must be non-zero.
fn rule_no_zero_percentage(_env: &Env, will: &Will) -> bool {
    for b in will.beneficiaries.iter() {
        if let Allocation::Percentage(0) = b.allocation {
            return false;
        }
    }
    true
}

/// Rule: the will must name at least one beneficiary (visible or hashed).
fn rule_has_beneficiary(_env: &Env, will: &Will) -> bool {
    !will.beneficiaries.is_empty() || !will.hashed_beneficiaries.is_empty()
}

/// Rule: no address appears more than once among visible beneficiaries.
fn rule_no_duplicate_beneficiary(_env: &Env, will: &Will) -> bool {
    let len = will.beneficiaries.len();
    for i in 0..len {
        for j in (i + 1)..len {
            if will.beneficiaries.get(i).unwrap().address
                == will.beneficiaries.get(j).unwrap().address
            {
                return false;
            }
        }
    }
    true
}

/// A named rule check, as entered into [`run_rules`]'s fixed rule table.
type Rule = (Symbol, fn(&Env, &Will) -> bool);

/// Executes the crate's fixed set of built-in rules against `will` and
/// returns every violation found (empty if `will` passes them all).
pub fn run_rules(env: &Env, will: &Will) -> Vec<RuleViolation> {
    let rules: [Rule; 3] = [
        (symbol_short!("nozerobp"), rule_no_zero_percentage),
        (symbol_short!("hasbenef"), rule_has_beneficiary),
        (symbol_short!("nodupben"), rule_no_duplicate_beneficiary),
    ];

    let mut violations = Vec::new(env);
    for (name, check) in rules.iter() {
        if !check(env, will) {
            violations.push_back(RuleViolation {
                rule_name: name.clone(),
            });
        }
    }
    violations
}

/// Convenience wrapper: `true` if `run_rules` found no violations.
pub fn is_valid(env: &Env, will: &Will) -> bool {
    run_rules(env, will).is_empty()
}
