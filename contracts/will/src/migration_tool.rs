//! Explicit, reportable migration operations layered on top of the
//! version-by-version machinery in [`crate::migration`] (issue #925).
//!
//! [`crate::migration::upgrade`] and [`crate::migration::migrate_to_version`]
//! already walk a `Will` through its per-version steps and assert structural
//! invariants after each one; they are the data-transformation + validation
//! core this module is built on. What was missing was a single entry point
//! that:
//!
//! 1. reports *what it did* (old version, new version, how many steps ran)
//!    rather than only the migrated value, so a caller or off-chain indexer
//!    can tell whether a migration actually happened;
//! 2. rejects an explicit target version up front with a typed error
//!    ([`WillError::InvalidMigrationTarget`]) instead of only inside the
//!    lower-level stepper; and
//! 3. offers a dry-run check (`plan_migration`) that reports the same
//!    information without mutating anything, for callers (e.g.
//!    `migrate_will`) that want to decide whether a write is worthwhile
//!    before touching storage.

use soroban_sdk::Env;

use crate::errors::WillError;
use crate::migration::{self, CURRENT_SCHEMA_VERSION};
use crate::types::Will;

/// Outcome of a migration operation: the version the will started at, the
/// version it ended at, and how many per-version steps were applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationReport {
    pub from_version: u32,
    pub to_version: u32,
    pub steps_applied: u32,
}

impl MigrationReport {
    /// `true` if the migration changed nothing (the will was already at the
    /// target version).
    pub const fn is_noop(&self) -> bool {
        self.from_version == self.to_version
    }
}

/// Reports what [`run_migration`] would do for `will` and `target_version`
/// without mutating `will` or running any migration step. Returns the same
/// error [`run_migration`] would return if the target is out of range.
pub fn plan_migration(will: &Will, target_version: u32) -> Result<MigrationReport, WillError> {
    validate_target(will, target_version)?;
    Ok(MigrationReport {
        from_version: will.schema_version,
        to_version: target_version,
        steps_applied: target_version - will.schema_version,
    })
}

/// Migrates `will` to `target_version`, applying every intermediate step via
/// [`crate::migration::migrate_to_version`] (which also runs
/// [`crate::migration::assert_migration_invariants`] after each step) and
/// returning both the migrated will and a [`MigrationReport`] describing
/// what happened.
///
/// Returns [`WillError::InvalidMigrationTarget`] if `target_version` exceeds
/// [`CURRENT_SCHEMA_VERSION`] or is below `will.schema_version` (this tool
/// never downgrades).
pub fn run_migration(
    env: &Env,
    will: Will,
    target_version: u32,
) -> Result<(Will, MigrationReport), WillError> {
    validate_target(&will, target_version)?;
    let from_version = will.schema_version;

    let migrated = migration::migrate_to_version(env, will, target_version)
        .map_err(|_| WillError::InvalidMigrationTarget)?;

    Ok((
        migrated,
        MigrationReport {
            from_version,
            to_version: target_version,
            steps_applied: target_version - from_version,
        },
    ))
}

/// Migrates `will` to [`CURRENT_SCHEMA_VERSION`], the common case.
pub fn run_migration_to_latest(env: &Env, will: Will) -> (Will, MigrationReport) {
    let from_version = will.schema_version;
    let migrated = migration::upgrade(env, will);
    (
        migrated,
        MigrationReport {
            from_version,
            to_version: CURRENT_SCHEMA_VERSION,
            steps_applied: CURRENT_SCHEMA_VERSION.saturating_sub(from_version),
        },
    )
}

fn validate_target(will: &Will, target_version: u32) -> Result<(), WillError> {
    if target_version > CURRENT_SCHEMA_VERSION || target_version < will.schema_version {
        return Err(WillError::InvalidMigrationTarget);
    }
    Ok(())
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

    /// Creates a real will through the contract's own `create_will` entry
    /// point and loads it back out of storage, so these tests exercise
    /// [`run_migration`]/[`plan_migration`] against a will with the exact
    /// shape the contract itself produces (matching the pattern used by
    /// `migrate_will_test.rs`).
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
    fn plan_reports_noop_when_already_at_target() {
        let env = Env::default();
        let will = make_test_will(&env);
        let target = will.schema_version;
        let report = plan_migration(&will, target).unwrap();
        assert!(report.is_noop());
        assert_eq!(report.steps_applied, 0);
    }

    #[test]
    fn plan_rejects_version_above_current() {
        let env = Env::default();
        let will = make_test_will(&env);
        let result = plan_migration(&will, CURRENT_SCHEMA_VERSION + 1);
        assert_eq!(result, Err(WillError::InvalidMigrationTarget));
    }

    #[test]
    fn plan_rejects_downgrade() {
        let env = Env::default();
        let mut will = make_test_will(&env);
        will.schema_version = CURRENT_SCHEMA_VERSION;
        let result = plan_migration(&will, 0);
        assert_eq!(result, Err(WillError::InvalidMigrationTarget));
    }

    #[test]
    fn run_migration_to_latest_reports_steps_and_upgrades() {
        let env = Env::default();
        let mut will = make_test_will(&env);
        will.schema_version = 0;
        let (migrated, report) = run_migration_to_latest(&env, will);
        assert_eq!(migrated.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(report.from_version, 0);
        assert_eq!(report.to_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(report.steps_applied, CURRENT_SCHEMA_VERSION);
        assert!(!report.is_noop());
    }

    #[test]
    fn run_migration_rejects_bad_target() {
        let env = Env::default();
        let will = make_test_will(&env);
        let result = run_migration(&env, will, CURRENT_SCHEMA_VERSION + 5);
        assert_eq!(result, Err(WillError::InvalidMigrationTarget));
    }

    #[test]
    fn run_migration_is_noop_for_current_version() {
        let env = Env::default();
        let mut will = make_test_will(&env);
        will.schema_version = CURRENT_SCHEMA_VERSION;
        let (migrated, report) =
            run_migration(&env, will.clone(), CURRENT_SCHEMA_VERSION).unwrap();
        assert_eq!(migrated, will);
        assert!(report.is_noop());
    }
}
