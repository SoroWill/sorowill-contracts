//! Contract transformation (#949).
//!
//! Converts a will's beneficiary list between the contract's native
//! representation ([`Beneficiary`]/[`Allocation`]) and a flattened,
//! transport-friendly representation (`(Address, basis_points)` pairs) that
//! is easier to hand to off-chain tooling or another contract's API.
//!
//! `FixedAmount` allocations have no fixed basis-point share, so the
//! transformation maps them to `0` and the caller is expected to treat a `0`
//! entry as "fixed amount, see the original list" rather than "no share".
//! The reverse transformation only reconstructs `Percentage` allocations;
//! it is intentionally lossy for fixed amounts, which is documented on
//! [`from_flat`].

use soroban_sdk::{Address, Env, Vec};

use crate::types::{Allocation, Beneficiary};

/// A flattened beneficiary record: an address paired with its percentage
/// share in basis points (`0` for a non-percentage allocation).
pub type FlatBeneficiary = (Address, u32);

/// Transforms a native beneficiary list into the flattened representation.
pub fn to_flat(env: &Env, beneficiaries: &Vec<Beneficiary>) -> Vec<FlatBeneficiary> {
    let mut out = Vec::new(env);
    for b in beneficiaries.iter() {
        let bp = match b.allocation {
            Allocation::Percentage(bp) => bp,
            Allocation::FixedAmount(_) => 0,
        };
        out.push_back((b.address.clone(), bp));
    }
    out
}

/// Transforms a flattened list back into native `Percentage` beneficiaries.
///
/// Entries with `bp == 0` are dropped, since they cannot be distinguished
/// from a deliberately-zero share and carry no reconstructible fixed amount.
pub fn from_flat(env: &Env, flat: &Vec<FlatBeneficiary>) -> Vec<Beneficiary> {
    let mut out = Vec::new(env);
    for (address, bp) in flat.iter() {
        if bp == 0 {
            continue;
        }
        out.push_back(Beneficiary {
            address: address.clone(),
            allocation: Allocation::Percentage(bp),
        });
    }
    out
}

/// Returns `true` if transforming `beneficiaries` to flat form and back
/// reproduces the same percentage-only beneficiaries (round-trip check used
/// by callers that need to validate the transformation is lossless for a
/// given list, e.g. one with no `FixedAmount` entries).
pub fn round_trips(env: &Env, beneficiaries: &Vec<Beneficiary>) -> bool {
    let flat = to_flat(env, beneficiaries);
    let back = from_flat(env, &flat);
    if back.len() != beneficiaries.len() {
        return false;
    }
    for i in 0..beneficiaries.len() {
        if back.get(i) != beneficiaries.get(i) {
            return false;
        }
    }
    true
}
