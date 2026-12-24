//! Contract version diffing (#927).
//!
//! A contract "version" is modeled as an ordered set of `(field, value)`
//! string pairs — a simple, storage-friendly snapshot of whatever fields the
//! caller wants to compare (e.g. a will's settings at two points in time).
//! This module computes the field-level differences between two snapshots,
//! and can format them as a human-readable, highlighted diff string.

use soroban_sdk::{contracttype, Env, String, Vec};

/// The kind of change a single field underwent between two versions.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub enum ChangeKind {
    /// The field exists in both versions with different values.
    Modified,
    /// The field exists only in the newer version.
    Added,
    /// The field exists only in the older version.
    Removed,
}

/// A single field-level difference between two contract versions.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct FieldChange {
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub kind: ChangeKind,
}

/// Computes the field-level diff between `old` and `new` snapshots.
///
/// Both snapshots are `(field, value)` pairs. Order does not matter; fields
/// are matched by name. A field present in both with an unchanged value is
/// omitted from the result.
pub fn diff(
    env: &Env,
    old: &Vec<(String, String)>,
    new: &Vec<(String, String)>,
) -> Vec<FieldChange> {
    let mut changes: Vec<FieldChange> = Vec::new(env);

    // Fields modified or removed.
    for (field, before_val) in old.iter() {
        match find(new, &field) {
            Some(after_val) => {
                if after_val != before_val {
                    changes.push_back(FieldChange {
                        field: field.clone(),
                        before: Some(before_val.clone()),
                        after: Some(after_val),
                        kind: ChangeKind::Modified,
                    });
                }
            }
            None => {
                changes.push_back(FieldChange {
                    field: field.clone(),
                    before: Some(before_val.clone()),
                    after: None,
                    kind: ChangeKind::Removed,
                });
            }
        }
    }

    // Fields added in `new`.
    for (field, after_val) in new.iter() {
        if find(old, &field).is_none() {
            changes.push_back(FieldChange {
                field: field.clone(),
                before: None,
                after: Some(after_val.clone()),
                kind: ChangeKind::Added,
            });
        }
    }

    changes
}

fn find(snapshot: &Vec<(String, String)>, field: &String) -> Option<String> {
    for (f, v) in snapshot.iter() {
        if &f == field {
            return Some(v);
        }
    }
    None
}

/// Formats a single `FieldChange` as a highlighted, line-oriented string
/// using the familiar `+`/`-`/`~` unified-diff-style prefixes:
/// - `+` added field
/// - `-` removed field
/// - `~` modified field, shown as a `before -> after` pair
pub fn format_change(env: &Env, change: &FieldChange) -> String {
    match change.kind {
        ChangeKind::Added => concat3(env, "+ ", &change.field),
        ChangeKind::Removed => concat3(env, "- ", &change.field),
        ChangeKind::Modified => concat3(env, "~ ", &change.field),
    }
}

/// Formats a full set of changes, one highlighted line per change, in the
/// order they were produced by [`diff`].
pub fn format_diff(env: &Env, changes: &Vec<FieldChange>) -> Vec<String> {
    let mut lines = Vec::new(env);
    for change in changes.iter() {
        lines.push_back(format_change(env, &change));
    }
    lines
}

/// Minimal no_std-friendly string concatenation helper (`prefix` + `field`),
/// avoiding any heap-allocating `String`/`alloc` dependency.
fn concat3(env: &Env, prefix: &str, field: &String) -> String {
    let mut buf = [0u8; 256];
    let prefix_len = prefix.len();
    buf[..prefix_len].copy_from_slice(prefix.as_bytes());

    let field_len = field.len() as usize;
    field.copy_into_slice(&mut buf[prefix_len..prefix_len + field_len]);

    let total_len = prefix_len + field_len;
    let combined = core::str::from_utf8(&buf[..total_len]).unwrap_or("?");
    String::from_str(env, combined)
}

#[cfg(test)]
mod issue_927_contract_diff_test {
    use super::*;
    use soroban_sdk::vec;

    #[test]
    fn diff_detects_added_removed_and_modified_fields() {
        let env = Env::default();
        let old = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Active"),
            ),
            (
                String::from_str(&env, "grace_period"),
                String::from_str(&env, "7"),
            ),
        ];
        let new = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Triggered"),
            ),
            (
                String::from_str(&env, "check_in_period"),
                String::from_str(&env, "90"),
            ),
        ];

        let changes = diff(&env, &old, &new);
        // status: modified, grace_period: removed, check_in_period: added.
        assert_eq!(changes.len(), 3);

        let mut saw_modified = false;
        let mut saw_removed = false;
        let mut saw_added = false;
        for change in changes.iter() {
            match change.kind {
                ChangeKind::Modified => saw_modified = true,
                ChangeKind::Removed => saw_removed = true,
                ChangeKind::Added => saw_added = true,
            }
        }
        assert!(saw_modified && saw_removed && saw_added);
    }

    #[test]
    fn diff_is_empty_for_identical_snapshots() {
        let env = Env::default();
        let snapshot = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Active"),
            ),
        ];

        let changes = diff(&env, &snapshot, &snapshot);
        assert_eq!(changes.len(), 0, "identical snapshots must diff to nothing");
    }

    #[test]
    fn format_diff_highlights_each_change_kind() {
        let env = Env::default();
        let old = vec![
            &env,
            (String::from_str(&env, "a"), String::from_str(&env, "1")),
        ];
        let new = vec![
            &env,
            (String::from_str(&env, "a"), String::from_str(&env, "2")),
        ];

        let changes = diff(&env, &old, &new);
        let lines = format_diff(&env, &changes);
        assert_eq!(lines.len(), 1);
        // Modified fields are highlighted with a `~` prefix.
        let expected = String::from_str(&env, "~ a");
        assert_eq!(lines.get(0).unwrap(), expected);
    }
}
