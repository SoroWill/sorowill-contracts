//! Contract version merging (#928).
//!
//! Merges two field-snapshot "branches" (see [`crate::contract_branch`])
//! that share a common ancestor snapshot, producing a merged snapshot or a
//! list of conflicting fields when both sides changed the same field to
//! different values relative to the ancestor (a three-way merge).

use soroban_sdk::{contracttype, Env, String, Vec};

use crate::WillError;

/// A field that both branches changed to different values relative to the
/// common ancestor, and that therefore cannot be merged automatically.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct Conflict {
    pub field: String,
    pub ours: String,
    pub theirs: String,
}

/// Attempts a three-way merge of `ours` and `theirs`, both derived from
/// `base`.
///
/// - A field unchanged on one side takes the other side's value.
/// - A field changed identically on both sides merges cleanly.
/// - A field changed differently on both sides is reported as a conflict.
///
/// Returns the merged snapshot on success, or the full list of conflicts on
/// failure (resolve them and retry via [`resolve`]).
pub fn merge(
    env: &Env,
    base: &Vec<(String, String)>,
    ours: &Vec<(String, String)>,
    theirs: &Vec<(String, String)>,
) -> Result<Vec<(String, String)>, Vec<Conflict>> {
    let conflicts = detect_conflicts(env, base, ours, theirs);
    if !conflicts.is_empty() {
        return Err(conflicts);
    }

    let mut merged: Vec<(String, String)> = Vec::new(env);
    let mut seen: Vec<String> = Vec::new(env);

    for (field, ours_val) in ours.iter() {
        let base_val = find(base, &field);
        let theirs_val = find(theirs, &field);
        let final_val = match (&base_val, &theirs_val) {
            // Theirs changed it, ours didn't: take theirs.
            (Some(b), Some(t)) if &ours_val == b && t != b => t.clone(),
            // Otherwise ours wins (identical change, or only ours changed it).
            _ => ours_val.clone(),
        };
        merged.push_back((field.clone(), final_val));
        seen.push_back(field.clone());
    }

    // Fields added only on `theirs`.
    for (field, theirs_val) in theirs.iter() {
        if find(base, &field).is_none() && !contains(&seen, &field) {
            merged.push_back((field.clone(), theirs_val.clone()));
        }
    }

    Ok(merged)
}

/// Detects conflicting fields between `ours` and `theirs` relative to
/// `base`, without producing a merged result.
pub fn detect_conflicts(
    env: &Env,
    base: &Vec<(String, String)>,
    ours: &Vec<(String, String)>,
    theirs: &Vec<(String, String)>,
) -> Vec<Conflict> {
    let mut conflicts = Vec::new(env);

    for (field, ours_val) in ours.iter() {
        if let Some(theirs_val) = find(theirs, &field) {
            let base_val = find(base, &field);
            let ours_changed = base_val.as_ref() != Some(&ours_val);
            let theirs_changed = base_val.as_ref() != Some(&theirs_val);
            if ours_changed && theirs_changed && ours_val != theirs_val {
                conflicts.push_back(Conflict {
                    field: field.clone(),
                    ours: ours_val.clone(),
                    theirs: theirs_val.clone(),
                });
            }
        }
    }

    conflicts
}

/// Resolves a previously-detected conflict set by applying caller-supplied
/// resolutions, then completes the merge. `resolutions` must cover every
/// field returned by [`detect_conflicts`], or [`WillError::VersionConflict`]
/// is returned.
pub fn resolve(
    env: &Env,
    base: &Vec<(String, String)>,
    ours: &Vec<(String, String)>,
    theirs: &Vec<(String, String)>,
    resolutions: &Vec<(String, String)>,
) -> Result<Vec<(String, String)>, WillError> {
    let conflicts = detect_conflicts(env, base, ours, theirs);
    for conflict in conflicts.iter() {
        if find(resolutions, &conflict.field).is_none() {
            return Err(WillError::VersionConflict);
        }
    }

    // Build the merge with conflicting fields forced to their resolution.
    let mut ours_patched: Vec<(String, String)> = Vec::new(env);
    for (field, val) in ours.iter() {
        let resolved = find(resolutions, &field).unwrap_or(val.clone());
        ours_patched.push_back((field.clone(), resolved));
    }
    let mut theirs_patched: Vec<(String, String)> = Vec::new(env);
    for (field, val) in theirs.iter() {
        let resolved = find(resolutions, &field).unwrap_or(val.clone());
        theirs_patched.push_back((field.clone(), resolved));
    }

    merge(env, base, &ours_patched, &theirs_patched).map_err(|_| WillError::VersionConflict)
}

fn find(snapshot: &Vec<(String, String)>, field: &String) -> Option<String> {
    for (f, v) in snapshot.iter() {
        if &f == field {
            return Some(v);
        }
    }
    None
}

fn contains(fields: &Vec<String>, field: &String) -> bool {
    for f in fields.iter() {
        if &f == field {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod issue_928_contract_merge_test {
    use super::*;
    use soroban_sdk::vec;

    #[test]
    fn merge_combines_non_overlapping_changes() {
        let env = Env::default();
        let base = vec![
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
        let ours = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Triggered"),
            ),
            (
                String::from_str(&env, "grace_period"),
                String::from_str(&env, "7"),
            ),
        ];
        let theirs = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Active"),
            ),
            (
                String::from_str(&env, "grace_period"),
                String::from_str(&env, "14"),
            ),
        ];

        let merged = merge(&env, &base, &ours, &theirs).expect("no conflict expected");
        assert_eq!(
            find(&merged, &String::from_str(&env, "status")),
            Some(String::from_str(&env, "Triggered"))
        );
        assert_eq!(
            find(&merged, &String::from_str(&env, "grace_period")),
            Some(String::from_str(&env, "14"))
        );
    }

    #[test]
    fn merge_reports_conflicting_fields() {
        let env = Env::default();
        let base = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Active"),
            ),
        ];
        let ours = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Triggered"),
            ),
        ];
        let theirs = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Cancelled"),
            ),
        ];

        let result = merge(&env, &base, &ours, &theirs);
        assert!(result.is_err());
        let conflicts = result.unwrap_err();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(
            conflicts.get(0).unwrap().field,
            String::from_str(&env, "status")
        );
    }

    #[test]
    fn resolve_completes_a_merge_after_conflicts_are_resolved() {
        let env = Env::default();
        let base = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Active"),
            ),
        ];
        let ours = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Triggered"),
            ),
        ];
        let theirs = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Cancelled"),
            ),
        ];

        // Missing resolution -> VersionConflict.
        let empty_resolutions: Vec<(String, String)> = Vec::new(&env);
        assert_eq!(
            resolve(&env, &base, &ours, &theirs, &empty_resolutions),
            Err(WillError::VersionConflict)
        );

        let resolutions = vec![
            &env,
            (
                String::from_str(&env, "status"),
                String::from_str(&env, "Cancelled"),
            ),
        ];
        let merged = resolve(&env, &base, &ours, &theirs, &resolutions).expect("resolved");
        assert_eq!(
            find(&merged, &String::from_str(&env, "status")),
            Some(String::from_str(&env, "Cancelled"))
        );
    }
}
