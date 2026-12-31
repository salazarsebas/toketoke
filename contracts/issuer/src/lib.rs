//! Creates the token, slowly, and does nothing else.
//!
//! There are no keys, no roles and no upgrade. One contract may call it, the
//! bridge, whose address is fixed at deployment. Whatever happens to the bridge,
//! a deposit creates tokens once, and never faster than the limit.
#![no_std]

use soroban_sdk::token::{StellarAssetClient, TokenClient};
use soroban_sdk::{
    Address, BytesN, Env, Vec, contract, contracterror, contractimpl, contracttype,
    panic_with_error,
};

/// Why nothing in the instance can be missing.
const SET: &str = "the constructor stored it";
const SECONDS_PER_DAY: i128 = 86_400;

/// Numbered from 200, apart from the bridge's and the asset contract's.
#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    BadRules = 200,
    /// This key created tokens before, or never may.
    KeyUsed = 201,
    /// More than the limit allows right now.
    TooFast = 202,
    TooMuch = 203,
    BadAmount = 204,
}

/// Fixed for good. Amounts are in the token's smallest unit.
#[contracttype]
#[derive(Clone)]
pub struct Rules {
    pub bridge: Address,
    pub token: Address,
    /// Most that can be created at once.
    pub burst: i128,
    /// How much of that comes back per day, a little every second.
    pub per_day: i128,
    /// Most that may exist.
    pub ceiling: i128,
}

#[contracttype]
#[derive(Clone)]
pub struct State {
    /// Created and not destroyed here. Holders can destroy tokens on their own,
    /// which this contract does not see, so at most this much exists.
    pub issued: i128,
    /// What could be created at `at`.
    pub available: i128,
    pub at: u64,
}

#[contracttype]
enum Key {
    Rules,
    State,
    Used(BytesN<32>),
}

#[contract]
pub struct Issuer;

#[contractimpl]
impl Issuer {
    pub fn __constructor(env: Env, rules: Rules) {
        if rules.burst <= 0 || rules.per_day <= 0 || rules.ceiling < rules.burst {
            panic_with_error!(&env, Error::BadRules)
        }
        let state = State {
            issued: 0,
            available: rules.burst,
            at: env.ledger().timestamp(),
        };
        env.storage().instance().set(&Key::Rules, &rules);
        env.storage().instance().set(&Key::State, &state);
    }

    /// Creates tokens for `key`, once and never again.
    pub fn mint(env: Env, key: BytesN<32>, payments: Vec<(Address, i128)>) {
        let (rules, mut s) = enter(&env);
        use_up(&env, key);
        let token = StellarAssetClient::new(&env, &rules.token);
        let mut sum = 0;
        for (to, amount) in payments {
            demand(&env, amount > 0, Error::BadAmount);
            sum += amount;
            token.mint(&to, &amount);
        }
        s.available = s.refilled(&rules, env.ledger().timestamp()) - sum;
        s.at = env.ledger().timestamp();
        s.issued += sum;
        demand(&env, s.available >= 0, Error::TooFast);
        demand(&env, s.issued <= rules.ceiling, Error::TooMuch);
        env.storage().instance().set(&Key::State, &s);
    }

    /// Makes sure that `key` never creates anything.
    pub fn void(env: Env, key: BytesN<32>) {
        enter(&env);
        use_up(&env, key);
    }

    /// Destroys tokens that the bridge holds. The bridge has to allow the call
    /// to the token as well.
    pub fn burn(env: Env, amount: i128) {
        let (rules, mut s) = enter(&env);
        TokenClient::new(&env, &rules.token).burn(&rules.bridge, &amount);
        s.issued -= amount;
        env.storage().instance().set(&Key::State, &s);
    }

    /// Whether `key` is used up.
    pub fn used(env: Env, key: BytesN<32>) -> bool {
        env.storage().persistent().has(&Key::Used(key))
    }

    pub fn state(env: Env) -> State {
        load(&env).1
    }

    /// Most that one call could create now.
    pub fn available(env: Env) -> i128 {
        let (rules, s) = load(&env);
        s.refilled(&rules, env.ledger().timestamp())
            .min(rules.ceiling - s.issued)
    }

    pub fn rules(env: Env) -> Rules {
        load(&env).0
    }
}

impl State {
    fn refilled(&self, rules: &Rules, now: u64) -> i128 {
        rules
            .burst
            .min(self.available + rules.per_day * i128::from(now - self.at) / SECONDS_PER_DAY)
    }
}

fn load(env: &Env) -> (Rules, State) {
    let store = env.storage().instance();
    (
        store.get(&Key::Rules).expect(SET),
        store.get(&Key::State).expect(SET),
    )
}

fn enter(env: &Env) -> (Rules, State) {
    let (rules, state) = load(env);
    rules.bridge.require_auth();
    (rules, state)
}

fn use_up(env: &Env, key: BytesN<32>) {
    let key = Key::Used(key);
    demand(env, !env.storage().persistent().has(&key), Error::KeyUsed);
    env.storage().persistent().set(&key, &());
}

fn demand(env: &Env, ok: bool, otherwise: Error) {
    if !ok {
        panic_with_error!(env, otherwise)
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
mod test;
