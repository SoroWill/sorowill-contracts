//! Contract version branching (#929).
//!
//! A "branch" is a named, independently-evolving field snapshot (see
//! [`crate::contract_diff`] for the snapshot format) scoped to a given will.
//! Branches are stored in persistent contract storage so they survive across
//! invocations, letting a caller create alternative drafts of a will's
//! settings, switch between them, and merge one branch's changes into
//! another via [`crate::contract_merge`].

use soroban_sdk::{contracttype, Env, Map, String, Vec};

use crate::contract_merge;
use crate::WillError;

/// Snapshot format shared with [`crate::contract_diff`] and
/// [`crate::contract_merge`]: an ordered set of `(field, value)` pairs.
pub type Snapshot = Vec<(String, String)>;

#[derive(Clone)]
#[contracttype]
enum DataKey {
    /// `will_id` -> map of branch name -> snapshot.
    Branches(u64),
    /// `will_id` -> name of the currently checked-out branch.
    CurrentBranch(u64),
}

const DEFAULT_BRANCH: &str = "main";

fn load_branches(env: &Env, will_id: u64) -> Map<String, Snapshot> {
    env.storage()
        .persistent()
        .get(&DataKey::Branches(will_id))
        .unwrap_or_else(|| Map::new(env))
}

fn save_branches(env: &Env, will_id: u64, branches: &Map<String, Snapshot>) {
    env.storage()
        .persistent()
        .set(&DataKey::Branches(will_id), branches);
}

/// Creates the initial `main` branch for `will_id` with `initial` as its
/// snapshot, if no branches exist yet for that will. Idempotent: calling it
/// again when branches already exist leaves them untouched.
pub fn init(env: &Env, will_id: u64, initial: &Snapshot) {
    let mut branches = load_branches(env, will_id);
    let main = String::from_str(env, DEFAULT_BRANCH);
    if branches.get(main.clone()).is_none() {
        branches.set(main.clone(), initial.clone());
        save_branches(env, will_id, &branches);
        env.storage()
            .persistent()
            .set(&DataKey::CurrentBranch(will_id), &main);
    }
}

/// Creates a new branch named `name` for `will_id`, branching off of
/// `from_snapshot`. Fails with [`WillError::VersionConflict`] if a branch
/// with that name already exists.
pub fn create_branch(
    env: &Env,
    will_id: u64,
    name: &String,
    from_snapshot: &Snapshot,
) -> Result<(), WillError> {
    let mut branches = load_branches(env, will_id);
    if branches.get(name.clone()).is_some() {
        return Err(WillError::VersionConflict);
    }
    branches.set(name.clone(), from_snapshot.clone());
    save_branches(env, will_id, &branches);
    Ok(())
}

/// Switches `will_id`'s checked-out branch to `name`. Fails with
/// [`WillError::VersionNotFound`] if the branch does not exist.
pub fn switch_branch(env: &Env, will_id: u64, name: &String) -> Result<(), WillError> {
    let branches = load_branches(env, will_id);
    if branches.get(name.clone()).is_none() {
        return Err(WillError::VersionNotFound);
    }
    env.storage()
        .persistent()
        .set(&DataKey::CurrentBranch(will_id), name);
    Ok(())
}

/// Returns the name of `will_id`'s currently checked-out branch, defaulting
/// to `"main"` if none has been set.
pub fn current_branch(env: &Env, will_id: u64) -> String {
    env.storage()
        .persistent()
        .get(&DataKey::CurrentBranch(will_id))
        .unwrap_or_else(|| String::from_str(env, DEFAULT_BRANCH))
}

/// Returns the snapshot stored for branch `name` on `will_id`, if it exists.
pub fn get_branch(env: &Env, will_id: u64, name: &String) -> Option<Snapshot> {
    load_branches(env, will_id).get(name.clone())
}

/// Updates the stored snapshot for an existing branch `name`.
pub fn set_branch_snapshot(
    env: &Env,
    will_id: u64,
    name: &String,
    snapshot: &Snapshot,
) -> Result<(), WillError> {
    let mut branches = load_branches(env, will_id);
    if branches.get(name.clone()).is_none() {
        return Err(WillError::VersionNotFound);
    }
    branches.set(name.clone(), snapshot.clone());
    save_branches(env, will_id, &branches);
    Ok(())
}

/// Merges `source` branch into `target` branch for `will_id`, using
/// `base` as the common-ancestor snapshot for the three-way merge. On
/// success, `target`'s stored snapshot is updated to the merge result.
pub fn merge_branches(
    env: &Env,
    will_id: u64,
    base: &Snapshot,
    target: &String,
    source: &String,
) -> Result<Snapshot, WillError> {
    let target_snapshot = get_branch(env, will_id, target).ok_or(WillError::VersionNotFound)?;
    let source_snapshot = get_branch(env, will_id, source).ok_or(WillError::VersionNotFound)?;

    let merged = contract_merge::merge(env, base, &target_snapshot, &source_snapshot)
        .map_err(|_| WillError::VersionConflict)?;

    set_branch_snapshot(env, will_id, target, &merged)?;
    Ok(merged)
}

#[cfg(test)]
mod issue_929_contract_branch_test {
    use super::*;
    use crate::WillContract;
    use soroban_sdk::vec;

    fn snapshot(env: &Env, status: &str) -> Snapshot {
        vec![
            env,
            (
                String::from_str(env, "status"),
                String::from_str(env, status),
            ),
        ]
    }

    #[test]
    fn create_and_switch_branches() {
        let env = Env::default();
        let contract_id = env.register(WillContract, ());
        env.as_contract(&contract_id, || {
            let will_id = 1u64;
            init(&env, will_id, &snapshot(&env, "Active"));

            let feature = String::from_str(&env, "feature");
            create_branch(&env, will_id, &feature, &snapshot(&env, "Active")).unwrap();

            assert_eq!(
                current_branch(&env, will_id),
                String::from_str(&env, "main")
            );
            switch_branch(&env, will_id, &feature).unwrap();
            assert_eq!(current_branch(&env, will_id), feature);

            // Creating the same branch name again conflicts.
            assert_eq!(
                create_branch(&env, will_id, &feature, &snapshot(&env, "Active")),
                Err(WillError::VersionConflict)
            );

            // Switching to an unknown branch fails.
            assert_eq!(
                switch_branch(&env, will_id, &String::from_str(&env, "nope")),
                Err(WillError::VersionNotFound)
            );
        });
    }

    #[test]
    fn merge_branches_combines_non_conflicting_changes() {
        let env = Env::default();
        let contract_id = env.register(WillContract, ());
        env.as_contract(&contract_id, || {
            let will_id = 2u64;
            let base = snapshot(&env, "Active");
            init(&env, will_id, &base);

            let feature = String::from_str(&env, "feature");
            create_branch(&env, will_id, &feature, &base).unwrap();
            set_branch_snapshot(&env, will_id, &feature, &snapshot(&env, "Triggered")).unwrap();

            let merged = merge_branches(
                &env,
                will_id,
                &base,
                &String::from_str(&env, "main"),
                &feature,
            )
            .unwrap();

            assert_eq!(
                merged.get(0).unwrap(),
                (
                    String::from_str(&env, "status"),
                    String::from_str(&env, "Triggered")
                )
            );
        });
    }
}
