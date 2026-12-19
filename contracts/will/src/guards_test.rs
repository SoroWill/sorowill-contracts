use crate::{
    guards, Allocation, Beneficiary, OperationWindow, Permission, Role, WillContract,
    WillContractClient, WillError,
};
use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::StellarAssetClient,
    vec, Address, BytesN, Env,
};

const DAY: u64 = 86_400;
const HOUR: u64 = 3_600;

struct T {
    env: Env,
    id: Address,
    c: WillContractClient<'static>,
    owner: Address,
    admin: Address,
    token: Address,
}

fn setup() -> T {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(DAY);
    let owner = Address::generate(&env);
    let admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(owner.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&owner, &10_000);
    let id = env.register(WillContract, ());
    let c = WillContractClient::new(&env, &id);
    c.init_roles(&admin);
    T {
        env,
        id,
        c,
        owner,
        admin,
        token,
    }
}

fn create(t: &T) -> Result<u64, ()> {
    t.c.try_create_will(
        &t.owner,
        &vec![&t.env, (t.token.clone(), 10_i128)],
        &vec![
            &t.env,
            Beneficiary {
                address: Address::generate(&t.env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &10,
        &2,
        &vec![&t.env],
        &0,
        &None,
        &0,
    )
    .map(|r| r.unwrap())
    .map_err(|_| ())
}

// ── #871 roles ──
#[test]
fn roles_and_permission_mapping() {
    let t = setup();
    let op = Address::generate(&t.env);
    let nobody = Address::generate(&t.env);
    assert_eq!(t.c.get_role(&t.admin), Some(Role::Admin));
    t.c.set_role(&t.admin, &op, &Some(Role::Operator));
    assert!(t.c.has_permission(&op, &Permission::ConfigureLimits));
    assert!(!t.c.has_permission(&op, &Permission::ConfigureWindow));
    assert!(!t.c.has_permission(&op, &Permission::ManageRoles));
    assert!(t.c.has_permission(&t.admin, &Permission::ConfigureWindow));
    assert!(!t.c.has_permission(&nobody, &Permission::ConfigureLimits));
}

#[test]
fn access_control_enforced() {
    let t = setup();
    let op = Address::generate(&t.env);
    let nobody = Address::generate(&t.env);
    let denied = Err(Ok(WillError::NotAuthorized.into()));
    assert_eq!(
        t.c.try_set_role(&nobody, &op, &Some(Role::Operator)),
        denied
    );
    t.c.set_role(&t.admin, &op, &Some(Role::Operator));
    t.c.set_rate_limit(&op, &5, &DAY);
    assert_eq!(t.c.try_set_rate_limit(&nobody, &1, &1), denied);
    assert_eq!(t.c.try_set_operation_window(&op, &1, &2), denied);
    assert_eq!(t.c.try_set_role(&op, &nobody, &Some(Role::Admin)), denied);
    t.c.set_role(&t.admin, &op, &None);
    assert_eq!(t.c.try_set_rate_limit(&op, &1, &1), denied);
}

#[test]
fn roles_init_once() {
    let t = setup();
    assert_eq!(
        t.c.try_init_roles(&Address::generate(&t.env)),
        Err(Ok(WillError::RolesAlreadyInitialized.into()))
    );
}

// ── #878 rate limit ──
#[test]
fn rate_limit_per_address_and_window_reset() {
    let t = setup();
    t.c.set_rate_limit(&t.admin, &2, &HOUR);
    assert_eq!(t.c.get_rate_limit().max_ops, 2);
    assert!(create(&t).is_ok());
    assert!(create(&t).is_ok());
    assert_eq!(
        t.c.try_create_will(
            &t.owner,
            &vec![&t.env, (t.token.clone(), 10_i128)],
            &vec![
                &t.env,
                Beneficiary {
                    address: Address::generate(&t.env),
                    allocation: Allocation::Percentage(10_000)
                }
            ],
            &10,
            &2,
            &vec![&t.env],
            &0,
            &None,
            &0,
        ),
        Err(Ok(WillError::RateLimitExceeded.into()))
    );
    // another address is unaffected
    let other = Address::generate(&t.env);
    StellarAssetClient::new(&t.env, &t.token).mint(&other, &100);
    t.c.create_will(
        &other,
        &vec![&t.env, (t.token.clone(), 10_i128)],
        &vec![
            &t.env,
            Beneficiary {
                address: Address::generate(&t.env),
                allocation: Allocation::Percentage(10_000),
            },
        ],
        &10,
        &2,
        &vec![&t.env],
        &0,
        &None,
        &0,
    );
    // window rolls over
    t.env.ledger().set_timestamp(DAY + HOUR);
    assert!(create(&t).is_ok());
}

#[test]
fn rate_limit_disabled_by_default() {
    let t = setup();
    for _ in 0..5 {
        assert!(create(&t).is_ok());
    }
}

// ── #877 time window ──
#[test]
fn window_membership() {
    let w = OperationWindow {
        start_hour: 9,
        end_hour: 17,
    };
    assert!(guards::in_window(w, 9 * HOUR));
    assert!(!guards::in_window(w, 17 * HOUR));
    assert!(!guards::in_window(w, 8 * HOUR + 3_599));
    let wrap = OperationWindow {
        start_hour: 22,
        end_hour: 6,
    };
    assert!(guards::in_window(wrap, 23 * HOUR));
    assert!(guards::in_window(wrap, 5 * HOUR));
    assert!(!guards::in_window(wrap, 12 * HOUR));
    assert!(guards::in_window(
        OperationWindow {
            start_hour: 3,
            end_hour: 3
        },
        12 * HOUR
    ));
}

#[test]
fn window_enforced_on_create() {
    let t = setup();
    t.c.set_operation_window(&t.admin, &9, &17);
    assert_eq!(
        t.c.get_operation_window(),
        OperationWindow {
            start_hour: 9,
            end_hour: 17
        }
    );
    t.env.ledger().set_timestamp(DAY + 3 * HOUR);
    assert!(create(&t).is_err());
    t.env.ledger().set_timestamp(DAY + 10 * HOUR);
    assert!(create(&t).is_ok());
    assert_eq!(
        t.c.try_set_operation_window(&t.admin, &24, &0),
        Err(Ok(WillError::InvalidPeriod.into()))
    );
}

// ── #870 replay guard ──
fn sign(t: &T, sk: &SigningKey, will_id: u64, nonce: u64) -> BytesN<64> {
    let msg = t
        .env
        .as_contract(&t.id, || guards::signed_message(&t.env, will_id, nonce));
    BytesN::from_array(
        &t.env,
        &sk.sign(&msg.iter().collect::<std::vec::Vec<u8>>())
            .to_bytes(),
    )
}

#[test]
fn signed_check_in_nonce_and_replay() {
    let t = setup();
    let id = create(&t).unwrap();
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let sig0 = sign(&t, &sk, id, 0);
    assert_eq!(
        t.c.try_signed_check_in(&id, &0, &sig0),
        Err(Ok(WillError::SigningKeyNotSet.into()))
    );
    t.c.set_signing_key(
        &id,
        &t.owner,
        &BytesN::from_array(&t.env, &sk.verifying_key().to_bytes()),
    );
    assert_eq!(t.c.get_signing_nonce(&id), 0);
    t.env.ledger().set_timestamp(DAY + 2 * DAY);
    t.c.signed_check_in(&id, &0, &sig0);
    assert_eq!(t.c.get_will(&id).last_checkin, 3 * DAY);
    assert_eq!(t.c.get_signing_nonce(&id), 1);
    // replay of the same signature
    assert_eq!(
        t.c.try_signed_check_in(&id, &0, &sig0),
        Err(Ok(WillError::ReplayedNonce.into()))
    );
    // skipped nonce
    let sig5 = sign(&t, &sk, id, 5);
    assert_eq!(
        t.c.try_signed_check_in(&id, &5, &sig5),
        Err(Ok(WillError::ReplayedNonce.into()))
    );
    t.env.ledger().set_timestamp(4 * DAY);
    t.c.signed_check_in(&id, &1, &sign(&t, &sk, id, 1));
}

#[test]
fn signed_check_in_rejects_bad_signature() {
    let t = setup();
    let id = create(&t).unwrap();
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let other = SigningKey::from_bytes(&[9u8; 32]);
    t.c.set_signing_key(
        &id,
        &t.owner,
        &BytesN::from_array(&t.env, &sk.verifying_key().to_bytes()),
    );
    t.env.ledger().set_timestamp(3 * DAY);
    assert!(t
        .c
        .try_signed_check_in(&id, &0, &sign(&t, &other, id, 0))
        .is_err());
    assert!(
        t.c.try_signed_check_in(&id, &0, &sign(&t, &sk, id, 1))
            .is_err(),
        "wrong nonce signed"
    );
    assert_eq!(
        t.c.get_signing_nonce(&id),
        0,
        "failed attempts consume nothing"
    );
}
