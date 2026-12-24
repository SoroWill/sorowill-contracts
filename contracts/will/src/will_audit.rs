//! Audit trail for will changes (issue #921).
//!
//! Every audited action emits a `vr_audit` event and is appended to a bounded
//! per-will ring buffer holding the last [`VR_AUDIT_CAP`] entries, each with a
//! sequence number, ledger timestamp and the acting address.

use soroban_sdk::{contractimpl, contracttype, symbol_short, Address, Env, Symbol, Vec};

use crate::will_access::{load, require_role, VrKey, VrRole};
use crate::{WillContract, WillContractArgs, WillContractClient};

/// Maximum audit entries retained per will.
pub const VR_AUDIT_CAP: u32 = 50;

/// One audit log entry.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VrAuditEntry {
    /// Monotonic sequence number, starting at 0.
    pub seq: u64,
    /// Ledger timestamp when the action happened.
    pub timestamp: u64,
    /// Address that performed the action.
    pub actor: Address,
    /// Short action name (for example `grant`, `rollback`).
    pub action: Symbol,
}

#[allow(deprecated)]
/// Appends an audit entry for `will_id` and emits a `vr_audit` event.
pub(crate) fn record(env: &Env, will_id: u64, actor: &Address, action: Symbol) {
    let seq: u64 = env
        .storage()
        .persistent()
        .get(&VrKey::AuditSeq(will_id))
        .unwrap_or(0);
    let timestamp = env.ledger().timestamp();
    let entry = VrAuditEntry {
        seq,
        timestamp,
        actor: actor.clone(),
        action: action.clone(),
    };
    let slot = (seq % VR_AUDIT_CAP as u64) as u32;
    env.storage()
        .persistent()
        .set(&VrKey::Audit(will_id, slot), &entry);
    env.storage()
        .persistent()
        .set(&VrKey::AuditSeq(will_id), &(seq + 1));
    env.events().publish(
        (symbol_short!("vr_audit"), will_id),
        (seq, timestamp, actor.clone(), action),
    );
}

#[contractimpl]
impl WillContract {
    /// Total number of audit entries ever recorded for `will_id`.
    pub fn vr_audit_count(env: Env, will_id: u64) -> u64 {
        env.storage()
            .persistent()
            .get(&VrKey::AuditSeq(will_id))
            .unwrap_or(0)
    }

    /// Returns the retained audit entries, oldest first. Owner or Auditor only.
    pub fn vr_audit_log(env: Env, will_id: u64, caller: Address) -> Vec<VrAuditEntry> {
        let will = load(&env, will_id);
        require_role(&env, &will, &caller, &[VrRole::Auditor]);
        let total = Self::vr_audit_count(env.clone(), will_id);
        let retained = if total > VR_AUDIT_CAP as u64 {
            VR_AUDIT_CAP as u64
        } else {
            total
        };
        let mut out = Vec::new(&env);
        let mut seq = total - retained;
        while seq < total {
            let slot = (seq % VR_AUDIT_CAP as u64) as u32;
            if let Some(entry) = env
                .storage()
                .persistent()
                .get::<_, VrAuditEntry>(&VrKey::Audit(will_id, slot))
            {
                out.push_back(entry);
            }
            seq += 1;
        }
        out
    }
}
