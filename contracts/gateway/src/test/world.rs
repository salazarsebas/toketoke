//! A gateway with its token, its issuer and both registries.

pub use super::guardians::*;
use crate::*;
use sha2::{Digest, Sha256};
use soroban_sdk::Vec as SVec;
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::token::{StellarAssetClient, TokenClient};

pub const MIN: i128 = 10_000;
pub const MAX: i128 = 10_000_000;
pub const FEE_MIN: i128 = 1_000;
pub const FEE_CEILING: i128 = 5_000;
pub const FEE_DELAY: u64 = 86_400;
pub const BURST: i128 = 100_000_000;
pub const PER_DAY: i128 = 100_000_000;
pub const CEILING: i128 = 10_000_000_000;
pub const WATCHERS: u32 = 3;
pub const STOP_LENGTH: u64 = 86_400;
pub const STOP_PAUSE: u64 = 7 * 86_400;
pub const VAULT: [u8; 32] = [0x22; 32];

pub fn fee_of(units: i128) -> i128 {
    FEE_MIN.max(units / 1_000)
}

pub struct World {
    pub env: Env,
    pub gateway: GatewayClient<'static>,
    pub issuer: issuer::IssuerClient<'static>,
    pub token: TokenClient<'static>,
    pub operators: Group,
    pub cosigners: Group,
    used: u64,
}

pub fn config(env: &Env) -> Config {
    let a = || Address::generate(env);
    let b = |x| BytesN::from_array(env, &[x; 32]);
    let mut last_address = [0; 32];
    last_address[12..].fill(0xff);
    let mut vault = VAULT;
    vault[..12].fill(0);
    Config {
        network: b(0x11),
        vault: BytesN::from_array(env, &vault),
        asset: b(0x33),
        last_address: BytesN::from_array(env, &last_address),
        token: a(),
        issuer: a(),
        operators: a(),
        cosigners: a(),
        treasury: env.register(Wallet, ()),
        council: a(),
        watchers: SVec::from_iter(env, (0..WATCHERS).map(|_| a())),
        minimum: MIN,
        maximum: MAX,
        fee_ppm: 1_000,
        fee_ceiling: FEE_CEILING,
        fee_delay: FEE_DELAY,
        stop_length: STOP_LENGTH,
        stop_pause: STOP_PAUSE,
    }
}

pub fn fees() -> Fees {
    Fees {
        min_in: FEE_MIN,
        min_out: FEE_MIN,
    }
}

impl World {
    pub fn new() -> Self {
        let env = env();
        let mut config = config(&env);
        let operators = group(&env, &config.council, 1, 7, 5);
        let cosigners = group(&env, &config.council, 101, 3, 2);
        config.operators = operators.registry.address.clone();
        config.cosigners = cosigners.registry.address.clone();
        config.token = env
            .register_stellar_asset_contract_v2(Address::generate(&env))
            .address();
        let gateway = Address::generate(&env);
        let rules = issuer::Rules {
            bridge: gateway.clone(),
            token: config.token.clone(),
            burst: BURST,
            per_day: PER_DAY,
            ceiling: CEILING,
        };
        deploy(&env, &config.issuer, "issuer", issuer::Issuer, (rules,));
        deploy(&env, &gateway, "gateway", Gateway, (config.clone(), fees()));
        StellarAssetClient::new(&env, &config.token).set_admin(&config.issuer);
        World {
            gateway: GatewayClient::new(&env, &gateway),
            issuer: issuer::IssuerClient::new(&env, &config.issuer),
            token: TokenClient::new(&env, &config.token),
            operators,
            cosigners,
            used: 0,
            env,
        }
    }

    pub fn wait(&self, seconds: u64) {
        self.env
            .ledger()
            .set_timestamp(self.env.ledger().timestamp() + seconds);
    }

    pub fn user(&self) -> Address {
        self.env.register(Wallet, ())
    }

    /// A classic account that can hold the token, and that many customers share.
    pub fn exchange(&self) -> Address {
        let account = account(&self.env, [9; 32]);
        StellarAssetClient::new(&self.env, &self.token.address).trust(&account);
        account
    }

    /// 32 bytes nobody used before.
    pub fn unused(&mut self) -> BytesN<32> {
        self.used += 1;
        let mut b = [0; 32];
        b[24..].copy_from_slice(&self.used.to_be_bytes());
        BytesN::from_array(&self.env, &b)
    }

    /// An address on the vault's network.
    pub fn payee(&self) -> BytesN<32> {
        let mut b = [0; 32];
        b[31] = 7;
        BytesN::from_array(&self.env, &b)
    }

    /// What an honest guardian reads on its own nodes. Shares nothing with the gateway.
    pub fn seen(&self, id: &BytesN<32>, to: &Address, units: i128) -> guardian_registry::Transfer {
        let config = self.gateway.config();
        guardian_registry::Transfer {
            source: guardian_registry::SourceEvent {
                network: config.network,
                emitter: config.vault,
                id: id.clone(),
                index: 0,
            },
            asset: config.asset,
            amount: units.unsigned_abs(),
            recipient: to.clone(),
            guardian_set: 1,
            expiry: (self.env.ledger().timestamp() / 43_200 + 2) * 43_200,
        }
    }

    /// The same for a deposit whose address stands for a memo too.
    pub fn seen_with(
        &self,
        id: &BytesN<32>,
        to: &Address,
        memo: u64,
        units: i128,
    ) -> guardian_registry::Transfer {
        let mut seen = self.seen(id, to, units);
        let hidden = Sha256::digest([&id.to_array()[..], &memo.to_be_bytes()].concat());
        seen.source.id = BytesN::from_array(&self.env, &hidden.into());
        seen.source.index = 1;
        seen
    }

    pub fn try_credit_as(
        &self,
        id: &BytesN<32>,
        to: &Address,
        units: i128,
        seen: &guardian_registry::Transfer,
    ) -> Tried<()> {
        self.try_credit_with(id, to, None, units, seen)
    }

    pub fn try_credit_with(
        &self,
        id: &BytesN<32>,
        to: &Address,
        memo: Option<u64>,
        units: i128,
        seen: &guardian_registry::Transfer,
    ) -> Tried<()> {
        let operators = self.operators.attest(seen);
        let cosigners = self.cosigners.attest(seen);
        self.gateway
            .try_credit(id, to, &memo, &units, &operators, &cosigners)
    }

    pub fn try_credit(&self, id: &BytesN<32>, to: &Address, units: i128) -> Tried<()> {
        self.try_credit_as(id, to, units, &self.seen(id, to, units))
    }

    /// A new user with what a deposit of `units` leaves after the fee.
    pub fn funded(&mut self, units: i128) -> Address {
        let (user, id) = (self.user(), self.unused());
        self.try_credit(&id, &user, units).unwrap().unwrap();
        user
    }
}
