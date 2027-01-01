//! Keeps an asset of Stellar while a token on Thruput stands for it.
//!
//! On the way to Thruput nobody has to be believed: the contract there checks a proof that `lock` was called. On the way
//! back it is the weaker direction, for now: this contract believes a quorum of operators and one of co-signers that the
//! tokens were burned. It pays slowly, and never more than it took in.
//!
//! It has no upgrade, and of its settings only the watchers and the smallest fees can change. The address of a contract on
//! Stellar follows from its creator and a salt and not from its settings. So the contract on Thruput is made first and
//! gets the address that this one will have, and neither needs to be told later.
//!
//! Amounts are units of the asset.
#![no_std]

#[cfg(test)]
extern crate std;

use soroban_sdk::token::TokenClient;
use soroban_sdk::xdr::ToXdr;
use soroban_sdk::{Address, BytesN, Env, Vec, contract, contractimpl, panic_with_error};

mod types;

use shared::PPM;
pub use types::*;

const SECONDS_PER_DAY: i128 = 86_400;
/// Why nothing in the instance can be missing.
const SET: &str = "the constructor stored it";

#[contract]
pub struct Escrow;

#[contractimpl]
impl Escrow {
    pub fn __constructor(env: Env, config: Config, fees: Fees) {
        let valid = fees.valid(config.fee_ceiling)
            && config.minimum > config.fee_ceiling
            && config.maximum >= config.minimum
            // Whatever can be locked at once can come back at once.
            && config.burst >= config.maximum
            && config.ceiling >= config.burst
            && config.per_day > 0
            && (0..PPM).contains(&config.fee_ppm)
            && config.fee_delay > 0
            && config.stop_pause > config.stop_length
            && config.thruput != nobody(&env)
            // One registry would make one quorum count twice.
            && config.operators != config.cosigners;
        demand(&env, valid, Error::BadConfig);
        let stops = Stops {
            locks: false,
            releases_until: 0,
            last: Vec::from_iter(&env, config.watchers.iter().map(|_| 0u64)),
        };
        let state = State {
            locked: 0,
            available: config.burst,
            at: env.ledger().timestamp(),
        };
        let store = env.storage().instance();
        store.set(&Key::Config, &config);
        store.set(&Key::State, &state);
        store.set(&Key::Stops, &stops);
        store.set(&Key::Fees, &FeePlan::from(fees));
    }

    /// Takes `units` and keeps the fee, unless that is more than `max_fee`. The rest is for `recipient` on Thruput, who
    /// gets it there with a proof of this call.
    pub fn lock(
        env: Env,
        owner: Address,
        salt: BytesN<32>,
        units: i128,
        recipient: BytesN<32>,
        max_fee: i128,
    ) -> BytesN<32> {
        owner.require_auth();
        let cfg = Self::config(env.clone());
        demand(&env, !Self::stops(env.clone()).locks, Error::Stopped);
        let id = Self::lock_id(env.clone(), owner.clone(), salt);
        demand(
            &env,
            Self::locked(env.clone(), id.clone()).is_none(),
            Error::AlreadyLocked,
        );
        let least = Self::fees(env.clone()).current.min_out;
        let fee = shared::fee(units, least, cfg.fee_ppm);
        demand(&env, fee <= max_fee, Error::FeeTooHigh);
        demand(&env, units >= cfg.minimum + fee, Error::AmountTooSmall);
        let sent = units - fee;
        demand(&env, sent <= cfg.maximum, Error::AmountTooLarge);
        let mut state = Self::state(env.clone());
        // Without the fee, which nobody makes tokens for.
        state.locked += sent;
        demand(&env, state.locked <= cfg.ceiling, Error::TooMuch);
        demand(
            &env,
            recipient != nobody(&env) && recipient != cfg.thruput,
            Error::BadRecipient,
        );

        TokenClient::new(&env, &cfg.token).transfer(&owner, env.current_contract_address(), &units);
        env.storage().instance().set(&Key::State, &state);
        let record = Lock {
            owner,
            units: sent,
            fee,
            recipient: recipient.clone(),
            at: env.ledger().timestamp(),
        };
        env.storage()
            .persistent()
            .set(&Key::Lock(id.clone()), &record);
        Locked {
            id: id.clone(),
            recipient,
            units: sent,
        }
        .publish(&env);
        id
    }

    pub fn lock_id(env: Env, owner: Address, salt: BytesN<32>) -> BytesN<32> {
        let mut b = owner.to_xdr(&env);
        b.append(&salt.into());
        env.crypto().sha256(&b).to_bytes()
    }

    /// Pays for a burn on Thruput that a quorum of each group attests, once for each `id`. Permissionless. If `to` cannot
    /// receive, or the limit is used up, the call fails and can be repeated.
    pub fn release(
        env: Env,
        id: BytesN<32>,
        to: Address,
        units: i128,
        operators: Attestation,
        cosigners: Attestation,
    ) {
        let cfg = Self::config(env.clone());
        let now = env.ledger().timestamp();
        demand(
            &env,
            now >= Self::stops(env.clone()).releases_until,
            Error::Stopped,
        );
        let least = Self::fees(env.clone()).current.min_in;
        let fee = shared::fee(units, least, cfg.fee_ppm);
        demand(&env, units > fee, Error::AmountTooSmall);
        // What is sent to any of these is lost, and what the escrow sends to itself would become a fee.
        let escrow = env.current_contract_address();
        let ours = [&cfg.token, &cfg.operators, &cfg.cosigners, &escrow];
        demand(
            &env,
            !ours.contains(&&to) && to.exists(),
            Error::BadRecipient,
        );
        demand(
            &env,
            !Self::released(env.clone(), id.clone()),
            Error::AlreadyReleased,
        );
        let source = SourceEvent {
            network: cfg.network.clone(),
            emitter: cfg.thruput.clone(),
            id: id.clone(),
            index: 0,
        };
        let registries = [(&cfg.operators, operators), (&cfg.cosigners, cosigners)];
        shared::check(&env, registries, &source, &cfg.asset, units, &to);

        let mut state = Self::state(env.clone());
        // The fee stays here. It counts all the same, because its tokens on Thruput are gone.
        demand(&env, units <= state.locked, Error::NotHeld);
        state.locked -= units;
        state.available = refilled(&cfg, &state, now) - units;
        state.at = now;
        demand(&env, state.available >= 0, Error::TooFast);
        env.storage().instance().set(&Key::State, &state);
        env.storage()
            .persistent()
            .set(&Key::Released(id.clone()), &());
        TokenClient::new(&env, &cfg.token).transfer(&escrow, &to, &(units - fee));
        Released { to, id, units, fee }.publish(&env);
    }

    /// Sends the collected fees to the treasury: everything that is not locked. A call of its own, so that a treasury that
    /// cannot receive stops nobody else. Permissionless.
    pub fn collect(env: Env) {
        let cfg = Self::config(env.clone());
        let token = TokenClient::new(&env, &cfg.token);
        let escrow = env.current_contract_address();
        let fees = token.balance(&escrow) - Self::state(env.clone()).locked;
        demand(&env, fees > 0, Error::NothingToDo);
        token.transfer(&escrow, &cfg.treasury, &fees);
    }

    // Stops. They close one direction each. A lock that is already made can always be proven on Thruput.

    /// No more locks until the council resumes them.
    pub fn stop_locks(env: Env, by: Address) {
        watcher(&env, &by);
        let stops = Self::stops(env.clone());
        set_stops(
            &env,
            &Stops {
                locks: true,
                ..stops
            },
        );
    }

    pub fn resume_locks(env: Env) {
        Self::config(env.clone()).council.require_auth();
        let stops = Self::stops(env.clone());
        set_stops(
            &env,
            &Stops {
                locks: false,
                ..stops
            },
        );
    }

    /// No more releases for `stop_length`. The same watcher can do it again only `stop_pause` later, so no single one can
    /// close the way out.
    pub fn stop_releases(env: Env, by: Address) {
        let i = watcher(&env, &by);
        let cfg = Self::config(env.clone());
        let now = env.ledger().timestamp();
        let mut s = Self::stops(env.clone());
        let last = s.last.get(i).unwrap_or(0);
        demand(
            &env,
            shared::may_stop(last, now, cfg.stop_pause),
            Error::StoppedRecently,
        );
        s.last.set(i, now);
        s.releases_until = now + cfg.stop_length;
        set_stops(&env, &s);
    }

    pub fn resume_releases(env: Env) {
        Self::config(env.clone()).council.require_auth();
        let stops = Self::stops(env.clone());
        set_stops(
            &env,
            &Stops {
                releases_until: 0,
                ..stops
            },
        );
    }

    /// Names the watchers anew. With the stolen key of one somebody could keep locks stopped for ever.
    pub fn appoint(env: Env, watchers: Vec<Address>) {
        let mut cfg = Self::config(env.clone());
        cfg.council.require_auth();
        let s = Self::stops(env.clone());
        let last = shared::carry_over(&env, &cfg.watchers, &s.last, &watchers);
        set_stops(&env, &Stops { last, ..s });
        cfg.watchers = watchers;
        env.storage().instance().set(&Key::Config, &cfg);
    }

    /// Changes the smallest fees: `min_in` of a release, `min_out` of a lock. Lower ones count at once, higher ones after
    /// `fee_delay`, so that everybody can see them coming.
    pub fn set_fees(env: Env, min_in: i128, min_out: i128) {
        let cfg = Self::config(env.clone());
        cfg.council.require_auth();
        let to = Fees { min_in, min_out };
        demand(&env, to.valid(cfg.fee_ceiling), Error::BadFees);
        let now = env.ledger().timestamp();
        let plan = Self::fees(env.clone()).change(to, now, cfg.fee_delay);
        env.storage().instance().set(&Key::Fees, &plan);
        let FeePlan {
            current,
            next,
            from,
        } = plan;
        FeesSet {
            current,
            next,
            from,
        }
        .publish(&env);
    }

    // Reading

    pub fn locked(env: Env, id: BytesN<32>) -> Option<Lock> {
        env.storage().persistent().get(&Key::Lock(id))
    }

    /// Whether the burn with this id was paid.
    pub fn released(env: Env, id: BytesN<32>) -> bool {
        env.storage().persistent().has(&Key::Released(id))
    }

    /// Most that one call could release now.
    pub fn available(env: Env) -> i128 {
        let state = Self::state(env.clone());
        let now = env.ledger().timestamp();
        refilled(&Self::config(env), &state, now).min(state.locked)
    }

    /// The smallest fees now, and which come next and when.
    pub fn fees(env: Env) -> FeePlan {
        let plan: FeePlan = env.storage().instance().get(&Key::Fees).expect(SET);
        plan.at(env.ledger().timestamp())
    }

    pub fn state(env: Env) -> State {
        env.storage().instance().get(&Key::State).expect(SET)
    }

    pub fn config(env: Env) -> Config {
        env.storage().instance().get(&Key::Config).expect(SET)
    }

    pub fn stops(env: Env) -> Stops {
        env.storage().instance().get(&Key::Stops).expect(SET)
    }
}

fn demand(env: &Env, ok: bool, otherwise: Error) {
    if !ok {
        panic_with_error!(env, otherwise)
    }
}

/// The address on Thruput that nobody has.
fn nobody(env: &Env) -> BytesN<32> {
    BytesN::from_array(env, &[0; 32])
}

/// What could be released at `now`.
fn refilled(cfg: &Config, state: &State, now: u64) -> i128 {
    cfg.burst
        .min(state.available + cfg.per_day * i128::from(now - state.at) / SECONDS_PER_DAY)
}

/// Position of `by` among the watchers, after proving who it is.
fn watcher(env: &Env, by: &Address) -> u32 {
    by.require_auth();
    match Escrow::config(env.clone()).watchers.first_index_of(by) {
        Some(i) => i,
        None => panic_with_error!(env, Error::NotAWatcher),
    }
}

fn set_stops(env: &Env, stops: &Stops) {
    env.storage().instance().set(&Key::Stops, stops);
}

#[cfg(test)]
mod test;
