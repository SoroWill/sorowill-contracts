//! Bounded, deterministic priority queue for protocol operations (#965).
//!
//! Operations are enqueued with one of four priority tiers. Within a tier the
//! queue is strictly FIFO. Fairness is enforced by *aging*: every time an item
//! is dequeued, the age of every remaining item is incremented, and an item
//! whose age reaches [`AGING_THRESHOLD`] is promoted one tier (never above
//! [`Priority::Critical`]). This guarantees a low-priority item cannot be
//! starved indefinitely by a continuous stream of higher-priority work.
//!
//! The queue is bounded by [`MAX_QUEUE_LEN`]; enqueueing beyond the bound
//! fails with [`WillError::QueueFull`] rather than silently dropping work.

use soroban_sdk::{contracttype, Env, Vec};

use crate::errors::WillError;

/// Maximum number of operations held by the queue at once.
pub const MAX_QUEUE_LEN: u32 = 64;

/// Number of dequeues an item may wait before being promoted one tier.
pub const AGING_THRESHOLD: u32 = 8;

/// Priority tiers, ordered from most to least urgent.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Priority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

impl Priority {
    /// Promote one tier, saturating at [`Priority::Critical`].
    pub fn promote(self) -> Priority {
        match self {
            Priority::Low => Priority::Normal,
            Priority::Normal => Priority::High,
            Priority::High => Priority::Critical,
            Priority::Critical => Priority::Critical,
        }
    }
}

/// A queued operation.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueueEntry {
    /// Monotonic insertion sequence, used for FIFO ordering within a tier.
    pub sequence: u64,
    /// Operation identifier (caller-defined).
    pub op_id: u64,
    /// Current priority tier (may have been promoted by aging).
    pub priority: Priority,
    /// Number of dequeues this entry has waited through.
    pub age: u32,
}

#[contracttype]
enum Key {
    Entries,
    NextSequence,
}

fn load(env: &Env) -> Vec<QueueEntry> {
    env.storage()
        .persistent()
        .get(&Key::Entries)
        .unwrap_or_else(|| Vec::new(env))
}

fn save(env: &Env, entries: &Vec<QueueEntry>) {
    let storage = env.storage().persistent();
    storage.set(&Key::Entries, entries);
    storage.extend_ttl(
        &Key::Entries,
        env.storage().max_ttl(),
        env.storage().max_ttl(),
    );
}

/// Number of entries currently queued.
pub fn len(env: &Env) -> u32 {
    load(env).len()
}

/// Enqueue `op_id` at `priority`. Returns the assigned sequence number.
///
/// Fails with [`WillError::QueueFull`] when the queue is at [`MAX_QUEUE_LEN`].
pub fn enqueue(env: &Env, op_id: u64, priority: Priority) -> Result<u64, WillError> {
    let mut entries = load(env);
    if entries.len() >= MAX_QUEUE_LEN {
        return Err(WillError::QueueFull);
    }
    let sequence = env
        .storage()
        .persistent()
        .get::<_, u64>(&Key::NextSequence)
        .unwrap_or(0)
        + 1;
    env.storage()
        .persistent()
        .set(&Key::NextSequence, &sequence);
    entries.push_back(QueueEntry {
        sequence,
        op_id,
        priority,
        age: 0,
    });
    save(env, &entries);
    Ok(sequence)
}

/// Remove and return the highest-priority entry, FIFO within a tier.
///
/// Every entry that remains in the queue ages by one; entries reaching
/// [`AGING_THRESHOLD`] are promoted one tier and their age resets.
pub fn dequeue(env: &Env) -> Option<QueueEntry> {
    let mut entries = load(env);
    if entries.is_empty() {
        return None;
    }

    // Pick the best entry: highest priority, then lowest sequence (FIFO).
    let mut best_idx: u32 = 0;
    let mut best = entries.get(0).unwrap();
    for i in 1..entries.len() {
        let candidate = entries.get(i).unwrap();
        let better = candidate.priority > best.priority
            || (candidate.priority == best.priority && candidate.sequence < best.sequence);
        if better {
            best_idx = i;
            best = candidate;
        }
    }

    entries.remove(best_idx);

    // Age the survivors and promote those that hit the threshold.
    let mut aged = Vec::new(env);
    for i in 0..entries.len() {
        let mut entry = entries.get(i).unwrap();
        entry.age += 1;
        if entry.age >= AGING_THRESHOLD {
            entry.priority = entry.priority.promote();
            entry.age = 0;
        }
        aged.push_back(entry);
    }
    save(env, &aged);

    Some(best)
}

/// Peek at the entry that would be returned by [`dequeue`] without mutating.
pub fn peek(env: &Env) -> Option<QueueEntry> {
    let entries = load(env);
    if entries.is_empty() {
        return None;
    }
    let mut best = entries.get(0).unwrap();
    for i in 1..entries.len() {
        let candidate = entries.get(i).unwrap();
        let better = candidate.priority > best.priority
            || (candidate.priority == best.priority && candidate.sequence < best.sequence);
        if better {
            best = candidate;
        }
    }
    Some(best)
}

/// Remove a specific operation from the queue, if present.
pub fn cancel(env: &Env, op_id: u64) -> bool {
    let entries = load(env);
    let mut kept = Vec::new(env);
    let mut removed = false;
    for i in 0..entries.len() {
        let entry = entries.get(i).unwrap();
        if entry.op_id == op_id {
            removed = true;
        } else {
            kept.push_back(entry);
        }
    }
    if removed {
        save(env, &kept);
    }
    removed
}

/// Drop every queued entry.
pub fn clear(env: &Env) {
    save(env, &Vec::new(env));
}
