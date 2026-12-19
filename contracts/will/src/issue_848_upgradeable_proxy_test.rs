//! Acceptance tests for issue #848: proxy implementation upgrades preserve state.

#![cfg(test)]

use soroban_sdk::{contract, contractimpl, testutils::Address as _, Address, Env};

#[contract]
pub struct ProxyFixtureV1;

#[contractimpl]
impl ProxyFixtureV1 {
    pub fn initialize(env: Env, value: u32) { env.storage().instance().set(&soroban_sdk::symbol_short!("value"), &value); }
    pub fn value(env: Env) -> u32 { env.storage().instance().get(&soroban_sdk::symbol_short!("value")).unwrap_or(0) }
}

#[contract]
pub struct ProxyFixtureV2;

#[contractimpl]
impl ProxyFixtureV2 {
    pub fn value(env: Env) -> u32 { env.storage().instance().get(&soroban_sdk::symbol_short!("value")).unwrap_or(0) + 1 }
}

#[test]
fn admin_upgrade_switches_implementation_without_losing_proxy_storage() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let implementation_v1 = env.register(ProxyFixtureV1, ());
    let implementation_v2 = env.register(ProxyFixtureV2, ());
    let proxy = crate::UpgradeableProxyClient::deploy(&env, &admin, &implementation_v1);

    proxy.initialize(&41);
    assert_eq!(proxy.value(), 41);
    proxy.upgrade(&admin, &implementation_v2);
    assert_eq!(proxy.implementation(), implementation_v2);
    assert_eq!(proxy.value(), 42);
}
