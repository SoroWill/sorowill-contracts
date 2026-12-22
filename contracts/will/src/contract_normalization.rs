//! Contract normalization (#950).
//!
//! Cleans up a raw beneficiary list before it is validated or stored:
//! duplicate addresses are merged (their percentage shares summed), zero-bp
//! percentage entries are dropped, and the result is ordered by address so
//! that two logically-equal lists compare equal regardless of input order.
//!
//! This is a pure data-cleanup step; it does not enforce that percentages
//! sum to 10,000 or that addresses are otherwise valid — that is
//! [`crate::contract_validation_rules`]'s job, run on the normalized output.

use soroban_sdk::{xdr::ToXdr, Address, Env, Vec};

use crate::types::{Allocation, Beneficiary};

/// Normalizes `beneficiaries`: merges duplicate addresses (summing
/// `Percentage` shares; a later `FixedAmount` entry for an address already
/// seen as `Percentage`, or vice versa, is kept as a separate merge target
/// by overwriting with the later entry, since the two kinds cannot be
/// summed), drops zero-bp percentage entries, and sorts by address bytes for
/// a canonical order.
pub fn normalize(env: &Env, beneficiaries: &Vec<Beneficiary>) -> Vec<Beneficiary> {
    let mut addresses: Vec<Address> = Vec::new(env);
    let mut merged: Vec<Beneficiary> = Vec::new(env);

    for b in beneficiaries.iter() {
        let mut idx: Option<u32> = None;
        for i in 0..addresses.len() {
            if addresses.get(i).unwrap() == b.address {
                idx = Some(i);
                break;
            }
        }
        match idx {
            None => {
                addresses.push_back(b.address.clone());
                merged.push_back(b.clone());
            }
            Some(i) => {
                let existing = merged.get(i).unwrap();
                let combined = match (existing.allocation.clone(), b.allocation.clone()) {
                    (Allocation::Percentage(a), Allocation::Percentage(c)) => {
                        Allocation::Percentage(a.saturating_add(c))
                    }
                    (_, other) => other,
                };
                merged.set(
                    i,
                    Beneficiary {
                        address: b.address.clone(),
                        allocation: combined,
                    },
                );
            }
        }
    }

    // Drop zero-bp percentage entries.
    let mut cleaned: Vec<Beneficiary> = Vec::new(env);
    for b in merged.iter() {
        if let Allocation::Percentage(0) = b.allocation {
            continue;
        }
        cleaned.push_back(b);
    }

    // Insertion-sort by address XDR bytes for a canonical, deterministic order.
    let len = cleaned.len();
    for i in 1..len {
        let mut j = i;
        while j > 0 {
            let a = cleaned.get(j - 1).unwrap();
            let b = cleaned.get(j).unwrap();
            if address_bytes(env, &a.address) > address_bytes(env, &b.address) {
                cleaned.set(j - 1, b.clone());
                cleaned.set(j, a.clone());
                j -= 1;
            } else {
                break;
            }
        }
    }

    cleaned
}

/// Returns a comparable byte representation of an address for canonical
/// ordering (addresses have no native `Ord` impl in `soroban_sdk`).
fn address_bytes(env: &Env, address: &Address) -> soroban_sdk::Bytes {
    address.to_xdr(env)
}
