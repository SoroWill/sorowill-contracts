//! Point-in-time snapshots of a `Will`'s state (issue #926).
//!
//! A snapshot is a defensive copy of a `Will` paired with a checksum over
//! its contents, taken before a risky multi-step operation (e.g. a batch
//! merge or migration) so the caller can detect, at restore time, whether
//! the value it is about to restore has been tampered with or is simply
//! stale relative to what was snapshotted. This module does not itself
//! persist snapshots to contract storage — callers decide whether a
//! snapshot belongs in storage, in an event payload, or only transiently on
//! the call stack — it only defines the snapshot value and its
//! creation/restoration/consistency-check operations.
//!
//! # Consistency
//!
//! [`Snapshot::checksum`] is a hash over the snapshotted will's XDR
//! encoding, computed via `sha256`. [`Snapshot::restore`] recomputes it over
//! the carried `will` and compares, so a snapshot that was corrupted (e.g. by
//! a buggy manual edit of its fields) is rejected rather than silently
//! restored.

use soroban_sdk::{xdr::ToXdr, BytesN, Env};

use crate::errors::WillError;
use crate::types::Will;

/// A captured copy of a `Will` plus the checksum that proves it has not been
/// altered since [`Snapshot::capture`] created it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    will: Will,
    checksum: BytesN<32>,
}

impl Snapshot {
    /// Captures `will`'s current state.
    pub fn capture(env: &Env, will: &Will) -> Self {
        let checksum = checksum_of(env, will);
        Snapshot {
            will: will.clone(),
            checksum,
        }
    }

    /// The will id this snapshot was taken of, without needing to restore
    /// first.
    pub fn will_id(&self) -> u64 {
        self.will.id
    }

    /// The schema version of the snapshotted will.
    pub fn schema_version(&self) -> u32 {
        self.will.schema_version
    }

    /// Verifies the snapshot's checksum still matches its carried `will` and,
    /// if so, returns a clone of it. Returns
    /// [`WillError::InvalidSnapshot`] if the checksum does not match
    /// (the snapshot was corrupted after capture).
    pub fn restore(&self, env: &Env) -> Result<Will, WillError> {
        if checksum_of(env, &self.will) != self.checksum {
            return Err(WillError::InvalidSnapshot);
        }
        Ok(self.will.clone())
    }

    /// `true` if `will` is identical, field-for-field, to the one this
    /// snapshot captured — useful to confirm nothing changed across an
    /// operation that was expected to be a no-op.
    pub fn matches(&self, will: &Will) -> bool {
        &self.will == will
    }
}

/// Hashes `will`'s XDR encoding with `sha256`. Soroban's `#[contracttype]`
/// XDR encoding is a deterministic function of the value's fields, so two
/// structurally identical wills always produce the same checksum and any
/// field-level change produces a different one.
pub(crate) fn checksum_of(env: &Env, will: &Will) -> BytesN<32> {
    let bytes = will.clone().to_xdr(env);
    env.crypto().sha256(&bytes).to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{
        testutils::{Address as _, Ledger},
        token::StellarAssetClient,
        vec, Address, Env,
    };

    use crate::{storage, Allocation, Beneficiary, WillContract, WillContractClient};

    fn make_test_will(env: &Env) -> Will {
        env.mock_all_auths();
        env.ledger().set_timestamp(1_700_000_000);

        let owner = Address::generate(env);
        let token_address = env
            .register_stellar_asset_contract_v2(owner.clone())
            .address();
        StellarAssetClient::new(env, &token_address).mint(&owner, &1_000_000);

        let contract_id = env.register(WillContract, ());
        let client = WillContractClient::new(env, &contract_id);

        let will_id = client.create_will(
            &owner,
            &vec![env, (token_address, 1_000_000_i128)],
            &vec![
                env,
                Beneficiary {
                    address: Address::generate(env),
                    allocation: Allocation::Percentage(10_000),
                },
            ],
            &90,
            &7,
            &vec![env],
            &0,
            &None,
            &0,
        );

        env.as_contract(&contract_id, || storage::load_will(env, will_id).unwrap())
    }

    #[test]
    fn capture_then_restore_returns_identical_will() {
        let env = Env::default();
        let will = make_test_will(&env);
        let snapshot = Snapshot::capture(&env, &will);

        let restored = snapshot.restore(&env).unwrap();
        assert_eq!(restored, will);
        assert!(snapshot.matches(&will));
    }

    #[test]
    fn restore_detects_tampering() {
        let env = Env::default();
        let will = make_test_will(&env);
        let mut snapshot = Snapshot::capture(&env, &will);

        // Simulate corruption: mutate the carried will without updating the
        // checksum that was captured alongside the original.
        snapshot.will.balance += 1;

        let result = snapshot.restore(&env);
        assert_eq!(result, Err(WillError::InvalidSnapshot));
    }

    #[test]
    fn matches_is_false_after_the_live_will_changes() {
        let env = Env::default();
        let will = make_test_will(&env);
        let snapshot = Snapshot::capture(&env, &will);

        let mut changed = will.clone();
        changed.balance += 1;
        assert!(!snapshot.matches(&changed));
    }

    #[test]
    fn accessors_expose_id_and_version_without_restoring() {
        let env = Env::default();
        let will = make_test_will(&env);
        let snapshot = Snapshot::capture(&env, &will);

        assert_eq!(snapshot.will_id(), will.id);
        assert_eq!(snapshot.schema_version(), will.schema_version);
    }
}
