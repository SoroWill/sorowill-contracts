//! Contract deprecation path (#874).
//!
//! The admin can publish a [`DeprecationNotice`]: the version that
//! deprecated the contract, a sunset date, an optional replacement contract,
//! and a link to the migration guide (`docs/migration-guide-deprecation.md`).
//! The contract moves through three phases:
//!
//! | Phase | When | Effect |
//! |---|---|---|
//! | `Active` | no notice | normal operation |
//! | `Deprecated` | notice published, before `sunset_at` | everything works; new-will entrypoints should warn via the `deprecat` event |
//! | `Sunset` | at or after `sunset_at` | [`ensure_not_sunset`] fails with [`WillError::ContractSunset`]; entrypoints that move existing funds out (release, cancel, withdraw) stay open so no funds are trapped |
//!
//! A sunset date can be moved later but never earlier than the minimum
//! notice period, so users always get [`MIN_NOTICE_SECONDS`] of warning.

use soroban_sdk::{contracttype, symbol_short, Address, Env, String};

use crate::errors::WillError;

/// Minimum time between publishing a notice and the sunset: 90 days.
pub const MIN_NOTICE_SECONDS: u64 = 90 * 24 * 60 * 60;

#[contracttype]
#[derive(Clone)]
enum DeprecationKey {
    Notice,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeprecationNotice {
    /// Encoded contract version that announced the deprecation.
    pub since_version: u32,
    pub announced_at: u64,
    pub sunset_at: u64,
    /// Contract that replaces this one, if already deployed.
    pub replacement: Option<Address>,
    /// Where to find migration instructions.
    pub migration_guide: String,
}

#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DeprecationPhase {
    Active,
    Deprecated,
    Sunset,
}

/// Publishes or updates the notice and emits a `deprecat` event. The
/// calling entrypoint must already have checked that the caller is the
/// admin.
///
/// # Errors
/// [`WillError::InvalidMigrationTarget`] if `sunset_at` is less than
/// [`MIN_NOTICE_SECONDS`] after the original announcement.
pub fn announce(
    env: &Env,
    since_version: u32,
    sunset_at: u64,
    replacement: Option<Address>,
    migration_guide: String,
) -> Result<DeprecationNotice, WillError> {
    let now = env.ledger().timestamp();
    // Moving the date keeps the original announcement time, so repeated
    // announcements cannot shorten the warning period.
    let announced_at = notice(env).map(|n| n.announced_at).unwrap_or(now);
    if sunset_at < announced_at.saturating_add(MIN_NOTICE_SECONDS) {
        return Err(WillError::InvalidMigrationTarget);
    }
    let notice = DeprecationNotice {
        since_version,
        announced_at,
        sunset_at,
        replacement,
        migration_guide,
    };
    env.storage()
        .instance()
        .set(&DeprecationKey::Notice, &notice);
    #[allow(deprecated)]
    env.events()
        .publish((symbol_short!("deprecat"),), notice.clone());
    Ok(notice)
}

/// Withdraws the notice (only before the sunset).
pub fn cancel(env: &Env) -> Result<(), WillError> {
    ensure_not_sunset(env)?;
    env.storage().instance().remove(&DeprecationKey::Notice);
    Ok(())
}

/// The current notice, if any.
pub fn notice(env: &Env) -> Option<DeprecationNotice> {
    env.storage().instance().get(&DeprecationKey::Notice)
}

/// The current phase.
pub fn phase(env: &Env) -> DeprecationPhase {
    match notice(env) {
        None => DeprecationPhase::Active,
        Some(n) if env.ledger().timestamp() >= n.sunset_at => DeprecationPhase::Sunset,
        Some(_) => DeprecationPhase::Deprecated,
    }
}

/// Fails with [`WillError::ContractSunset`] once the sunset date has passed.
/// Call it from entrypoints that create wills or add funds.
pub fn ensure_not_sunset(env: &Env) -> Result<(), WillError> {
    if phase(env) == DeprecationPhase::Sunset {
        Err(WillError::ContractSunset)
    } else {
        Ok(())
    }
}
