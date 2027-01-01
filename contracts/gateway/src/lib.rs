//! The contract on Stellar that belongs to one vault on a network with accounts.
//!
//! It creates tokens for a deposit that operators and co-signers both attest, and burns them for a withdrawal that the
//! guardians then have the vault pay. Unlike the bridge for Bitcoin it cannot check the other network: it believes a
//! quorum of both groups. It has no upgrade, and of its settings only the watchers and the smallest fees can change.
//!
//! Amounts are units of the token.
#![no_std]

#[cfg(test)]
extern crate std;

use soroban_sdk::address_payload::AddressPayload;
use soroban_sdk::auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation};
use soroban_sdk::token::TokenClient;
use soroban_sdk::xdr::{FromXdr, ToXdr};
use soroban_sdk::{
    Address, Bytes, BytesN, Env, IntoVal, MuxedAddress, Vec, contract, contractimpl,
    panic_with_error, symbol_short, vec,
};

mod types;

use shared::PPM;
pub use types::*;

/// Why nothing in the instance can be missing.
const SET: &str = "the constructor stored it";

#[contract]
pub struct Gateway;

#[contractimpl]
impl Gateway {
    pub fn __constructor(env: Env, config: Config, fees: Fees) {
        // The issuer creates no empty payment, so there is always a fee. And what the vault takes in at least has to
        // leave something after the highest one that the council could set.
        let valid = fees.valid(config.fee_ceiling)
            && config.minimum > config.fee_ceiling
            && config.fee_delay > 0
            && config.maximum >= config.minimum
            && (0..PPM).contains(&config.fee_ppm)
            && config.vault <= config.last_address
            && config.stop_pause > config.stop_length
            // One registry would make one quorum count twice.
            && config.operators != config.cosigners;
        demand(&env, valid, Error::BadConfig);
        let last = Vec::from_iter(&env, config.watchers.iter().map(|_| 0u64));
        let stops = Stops {
            credits: false,
            withdrawals_until: 0,
            last,
        };
        env.storage().instance().set(&Key::Config, &config);
        env.storage().instance().set(&Key::Stops, &stops);
        env.storage()
            .instance()
            .set(&Key::Fees, &FeePlan::from(fees));
    }

    /// Creates tokens for a deposit that a quorum of each group attests. Permissionless: the guardians checked that the
    /// address the coins were sent to stands for `to` and `memo`. If `to` cannot receive, the call fails and can be
    /// repeated.
    ///
    /// A `memo` is for an account that an exchange shares among its customers. The token's own event then carries it.
    pub fn credit(
        env: Env,
        id: BytesN<32>,
        to: Address,
        memo: Option<u64>,
        units: i128,
        operators: Attestation,
        cosigners: Attestation,
    ) {
        let cfg = Self::config(env.clone());
        demand(&env, !Self::stops(env.clone()).credits, Error::Stopped);
        let least = Self::fees(env.clone()).current.min_in;
        let fee = shared::fee(units, least, cfg.fee_ppm);
        demand(&env, units > fee, Error::AmountTooSmall);
        // The asset contract would accept all of these.
        let gateway = env.current_contract_address();
        let ours = [
            &cfg.token,
            &cfg.issuer,
            &cfg.operators,
            &cfg.cosigners,
            &gateway,
        ];
        demand(
            &env,
            !ours.contains(&&to) && to.exists(),
            Error::BadRecipient,
        );
        // The index tells the two kinds apart. Otherwise somebody could take the attested id of a deposit with a memo
        // for the id of another deposit without one, and credit it a second time.
        let (attested, index) = match memo {
            Some(memo) => (memo_id(&env, &id, memo), 1),
            None => (id.clone(), 0),
        };
        let source = SourceEvent {
            network: cfg.network.clone(),
            emitter: cfg.vault.clone(),
            id: attested,
            index,
        };
        let registries = [(&cfg.operators, operators), (&cfg.cosigners, cosigners)];
        shared::check(&env, registries, &source, &cfg.asset, units, &to);
        // The issuer uses each id once.
        let issuer = IssuerClient::new(&env, &cfg.issuer);
        match memo {
            None => issuer.mint(&id, &vec![&env, (to.clone(), units - fee), (gateway, fee)]),
            // Only a transfer can carry a memo.
            Some(memo) => {
                let customer = shared_account(&env, &to, memo);
                issuer.mint(&id, &vec![&env, (gateway.clone(), units)]);
                TokenClient::new(&env, &cfg.token).transfer(&gateway, &customer, &(units - fee));
            }
        }
        Credited {
            to,
            id,
            memo,
            units,
            fee,
        }
        .publish(&env);
    }

    /// Takes `units`, burns what the vault is to pay and keeps the fee, unless that is more than `max_fee`. Guardians sign
    /// the release from the record.
    pub fn withdraw(
        env: Env,
        owner: Address,
        salt: BytesN<32>,
        units: i128,
        recipient: BytesN<32>,
        max_fee: i128,
    ) -> BytesN<32> {
        owner.require_auth();
        let cfg = Self::config(env.clone());
        let now = env.ledger().timestamp();
        demand(
            &env,
            now >= Self::stops(env.clone()).withdrawals_until,
            Error::Stopped,
        );
        let id = Self::withdrawal_id(env.clone(), owner.clone(), salt);
        demand(
            &env,
            Self::withdrawal(env.clone(), id.clone()).is_none(),
            Error::AlreadyRequested,
        );
        let least = Self::fees(env.clone()).current.min_out;
        let fee = shared::fee(units, least, cfg.fee_ppm);
        demand(&env, fee <= max_fee, Error::FeeTooHigh);
        // What the vault cannot pay must not be burned.
        demand(&env, units >= cfg.minimum + fee, Error::AmountTooSmall);
        let paid = units - fee;
        demand(&env, paid <= cfg.maximum, Error::AmountTooLarge);
        demand(
            &env,
            recipient != BytesN::from_array(&env, &[0; 32])
                && recipient <= cfg.last_address
                && recipient != cfg.vault,
            Error::BadRecipient,
        );

        let gateway = env.current_contract_address();
        TokenClient::new(&env, &cfg.token).transfer(&owner, &gateway, &units);
        burn(&env, &cfg, paid);
        let record = Withdrawal {
            owner: owner.clone(),
            units: paid,
            fee,
            recipient,
            at: now,
        };
        env.storage()
            .persistent()
            .set(&Key::Withdrawal(id.clone()), &record);
        Withdrawn {
            owner,
            id: id.clone(),
        }
        .publish(&env);
        id
    }

    pub fn withdrawal_id(env: Env, owner: Address, salt: BytesN<32>) -> BytesN<32> {
        let mut b = owner.to_xdr(&env);
        b.append(&salt.into());
        env.crypto().sha256(&b).to_bytes()
    }

    /// Sends the collected fees to the treasury. A call of its own, so that a treasury that cannot receive stops nobody
    /// else. Permissionless.
    pub fn collect(env: Env) {
        let cfg = Self::config(env.clone());
        let token = TokenClient::new(&env, &cfg.token);
        let gateway = env.current_contract_address();
        let fees = token.balance(&gateway);
        demand(&env, fees > 0, Error::NothingToDo);
        token.transfer(&gateway, &cfg.treasury, &fees);
    }

    // Stops. They close one direction each. While withdrawals are stopped the guardians also sign no release for what is
    // burned already, and go on when the stop is over.

    /// No more credits until the council resumes them.
    pub fn stop_credits(env: Env, by: Address) {
        watcher(&env, &by);
        set_stops(
            &env,
            &Stops {
                credits: true,
                ..Self::stops(env.clone())
            },
        );
    }

    pub fn resume_credits(env: Env) {
        Self::config(env.clone()).council.require_auth();
        set_stops(
            &env,
            &Stops {
                credits: false,
                ..Self::stops(env.clone())
            },
        );
    }

    /// No more withdrawals for `stop_length`. The same watcher can do it again only `stop_pause` later, so no single one
    /// can close the way out.
    pub fn stop_withdrawals(env: Env, by: Address) {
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
        s.withdrawals_until = now + cfg.stop_length;
        set_stops(&env, &s);
    }

    pub fn resume_withdrawals(env: Env) {
        Self::config(env.clone()).council.require_auth();
        set_stops(
            &env,
            &Stops {
                withdrawals_until: 0,
                ..Self::stops(env.clone())
            },
        );
    }

    /// Names the watchers anew. With the stolen key of one somebody could keep credits stopped for ever.
    pub fn appoint(env: Env, watchers: Vec<Address>) {
        let mut cfg = Self::config(env.clone());
        cfg.council.require_auth();
        let s = Self::stops(env.clone());
        let last = shared::carry_over(&env, &cfg.watchers, &s.last, &watchers);
        set_stops(&env, &Stops { last, ..s });
        cfg.watchers = watchers;
        env.storage().instance().set(&Key::Config, &cfg);
    }

    /// Changes the smallest fees. Lower ones count at once, higher ones after `fee_delay`, so that everybody can see them
    /// coming.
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

    /// The smallest fees now, and which come next and when.
    pub fn fees(env: Env) -> FeePlan {
        let plan: FeePlan = env.storage().instance().get(&Key::Fees).expect(SET);
        plan.at(env.ledger().timestamp())
    }

    pub fn withdrawal(env: Env, id: BytesN<32>) -> Option<Withdrawal> {
        env.storage().persistent().get(&Key::Withdrawal(id))
    }

    /// Whether the deposit with this id created its tokens.
    pub fn credited(env: Env, id: BytesN<32>) -> bool {
        IssuerClient::new(&env, &Self::config(env.clone()).issuer).used(&id)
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

/// The id that guardians attest for a deposit with a memo. The registries know no memo, so it is hidden in here.
fn memo_id(env: &Env, id: &BytesN<32>, memo: u64) -> BytesN<32> {
    let mut b = Bytes::from(id);
    b.extend_from_array(&memo.to_be_bytes());
    env.crypto().sha256(&b).to_bytes()
}

/// The account `to` for the customer `memo`. The SDK makes such an address only from its text or its XDR.
fn shared_account(env: &Env, to: &Address, memo: u64) -> MuxedAddress {
    let Some(AddressPayload::AccountIdPublicKeyEd25519(key)) = AddressPayload::from_address(to)
    else {
        panic_with_error!(env, Error::MemoNotAllowed)
    };
    // SCV_ADDRESS, SC_ADDRESS_TYPE_MUXED_ACCOUNT, the id, the key.
    let mut xdr = Bytes::from_array(env, &[0, 0, 0, 18, 0, 0, 0, 2]);
    xdr.extend_from_array(&memo.to_be_bytes());
    xdr.append(key.as_ref());
    MuxedAddress::from_xdr(env, &xdr).expect("this is how XDR writes it")
}

/// Position of `by` among the watchers, after proving who it is.
fn watcher(env: &Env, by: &Address) -> u32 {
    by.require_auth();
    match Gateway::config(env.clone()).watchers.first_index_of(by) {
        Some(i) => i,
        None => panic_with_error!(env, Error::NotAWatcher),
    }
}

fn set_stops(env: &Env, stops: &Stops) {
    env.storage().instance().set(&Key::Stops, stops);
}

/// The issuer burns what the gateway holds, and the token asks the holder.
fn burn(env: &Env, cfg: &Config, units: i128) {
    env.authorize_as_current_contract(vec![
        env,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: cfg.token.clone(),
                fn_name: symbol_short!("burn"),
                args: (env.current_contract_address(), units).into_val(env),
            },
            sub_invocations: vec![env],
        }),
    ]);
    IssuerClient::new(env, &cfg.issuer).burn(&units);
}

#[cfg(test)]
mod test;
