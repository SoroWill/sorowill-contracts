//! Contract version tagging (#930).
//!
//! A "tag" is an immutable, named pointer to a specific version snapshot of
//! a will (see [`crate::contract_diff`] for the snapshot format), scoped per
//! will. Tags let callers mark important versions (e.g. "before this
//! guardian change") and look them back up by name later.

use soroban_sdk::{contracttype, Env, Map, String, Vec};

use crate::WillError;

/// Snapshot format shared with [`crate::contract_diff`],
/// [`crate::contract_merge`], and [`crate::contract_branch`].
pub type Snapshot = Vec<(String, String)>;

/// A tag: an immutable snapshot plus the sequential version number it was
/// taken at.
#[derive(Clone, Debug, PartialEq, Eq)]
#[contracttype]
pub struct Tag {
    pub version: u32,
    pub snapshot: Snapshot,
}

#[contracttype]
enum DataKey {
    /// `will_id` -> map of tag name -> `Tag`.
    Tags(u64),
}

fn load_tags(env: &Env, will_id: u64) -> Map<String, Tag> {
    env.storage()
        .persistent()
        .get(&DataKey::Tags(will_id))
        .unwrap_or_else(|| Map::new(env))
}

fn save_tags(env: &Env, will_id: u64, tags: &Map<String, Tag>) {
    env.storage()
        .persistent()
        .set(&DataKey::Tags(will_id), tags);
}

/// Creates a tag named `name` for `will_id`, pointing at `version`/`snapshot`.
/// Fails with [`WillError::VersionConflict`] if a tag with that name already
/// exists for this will — tags are immutable once created.
pub fn create_tag(
    env: &Env,
    will_id: u64,
    name: &String,
    version: u32,
    snapshot: &Snapshot,
) -> Result<(), WillError> {
    let mut tags = load_tags(env, will_id);
    if tags.get(name.clone()).is_some() {
        return Err(WillError::VersionConflict);
    }
    tags.set(
        name.clone(),
        Tag {
            version,
            snapshot: snapshot.clone(),
        },
    );
    save_tags(env, will_id, &tags);
    Ok(())
}

/// Retrieves the tag named `name` for `will_id`, if it exists.
pub fn get_tag(env: &Env, will_id: u64, name: &String) -> Result<Tag, WillError> {
    load_tags(env, will_id)
        .get(name.clone())
        .ok_or(WillError::VersionNotFound)
}

/// Returns every tag name recorded for `will_id`.
pub fn list_tags(env: &Env, will_id: u64) -> Vec<String> {
    load_tags(env, will_id).keys()
}

/// Looks up the version number recorded under tag `name` for `will_id`.
pub fn version_of(env: &Env, will_id: u64, name: &String) -> Result<u32, WillError> {
    get_tag(env, will_id, name).map(|tag| tag.version)
}

#[cfg(test)]
mod issue_930_contract_tags_test {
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
    fn create_and_retrieve_a_tag() {
        let env = Env::default();
        let contract_id = env.register(WillContract, ());
        env.as_contract(&contract_id, || {
            let will_id = 1u64;
            let name = String::from_str(&env, "v1-before-guardian-change");
            create_tag(&env, will_id, &name, 1, &snapshot(&env, "Active")).unwrap();

            let tag = get_tag(&env, will_id, &name).unwrap();
            assert_eq!(tag.version, 1);
            assert_eq!(version_of(&env, will_id, &name).unwrap(), 1);

            // Duplicate tag name conflicts.
            assert_eq!(
                create_tag(&env, will_id, &name, 2, &snapshot(&env, "Triggered")),
                Err(WillError::VersionConflict)
            );

            // Unknown tag -> VersionNotFound.
            assert_eq!(
                get_tag(&env, will_id, &String::from_str(&env, "nope")),
                Err(WillError::VersionNotFound)
            );
        });
    }

    #[test]
    fn list_tags_returns_every_recorded_name() {
        let env = Env::default();
        let contract_id = env.register(WillContract, ());
        env.as_contract(&contract_id, || {
            let will_id = 2u64;
            create_tag(
                &env,
                will_id,
                &String::from_str(&env, "v1"),
                1,
                &snapshot(&env, "Active"),
            )
            .unwrap();
            create_tag(
                &env,
                will_id,
                &String::from_str(&env, "v2"),
                2,
                &snapshot(&env, "Triggered"),
            )
            .unwrap();

            assert_eq!(list_tags(&env, will_id).len(), 2);
        });
    }
}
