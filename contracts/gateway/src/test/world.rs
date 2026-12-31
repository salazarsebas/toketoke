//! A gateway with its token, its issuer and both registries.

use crate::*;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use soroban_sdk::testutils::{Address as _, EnvTestConfig, Ledger, Register};
use soroban_sdk::token::{StellarAssetClient, TokenClient};
use soroban_sdk::{ConstructorArgs, ConversionError, InvokeError, Vec as SVec};
use std::vec::Vec;

pub const START: u64 = 1_800_000_000;
pub const MIN: i128 = 10_000;
pub const MAX: i128 = 10_000_000;
pub const FEE_MIN: i128 = 1_000;
pub const BURST: i128 = 100_000_000;
pub const PER_DAY: i128 = 100_000_000;
pub const CEILING: i128 = 10_000_000_000;
pub const WATCHERS: u32 = 3;
pub const STOP_LENGTH: u64 = 86_400;
pub const STOP_PAUSE: u64 = 7 * 86_400;
pub const VALIDITY: u64 = 86_400;
pub const VAULT: [u8; 32] = [0x22; 32];

pub type Tried<T> = Result<Result<T, ConversionError>, Result<soroban_sdk::Error, InvokeError>>;

/// The contract error of a refused call.
pub fn code<T>(r: Tried<T>) -> u32 {
    match r {
        Err(Ok(e)) => e.get_code(),
        Err(Err(InvokeError::Contract(c))) => c,
        Err(Err(_)) => panic!("the host stopped the call"),
        Ok(_) => panic!("the call went through"),
    }
}

pub fn fee_of(units: i128) -> i128 {
    FEE_MIN.max(units / 1_000)
}

#[soroban_sdk::contract]
pub struct Wallet;
#[soroban_sdk::contractimpl]
impl Wallet {}

pub struct Group {
    pub registry: guardian_registry::GuardianRegistryClient<'static>,
    pub keys: Vec<SigningKey>,
    pub quorum: usize,
}

impl Group {
    /// The signatures of `signers` on `t` for this group's registry, taken as made by the first keys.
    pub fn signed_by(
        &self,
        t: &guardian_registry::Transfer,
        signers: &[SigningKey],
    ) -> Attestation {
        let env = &self.registry.env;
        let digest = self.registry.digest(t).to_array();
        let message =
            Sha256::digest([&b"Stellar Signed Message:\n"[..], &digest].concat()).to_vec();
        let signatures = signers
            .iter()
            .map(|k| BytesN::from_array(env, &k.sign(&message).to_bytes()));
        Attestation {
            guardian_set: t.guardian_set,
            expiry: t.expiry,
            quorum: Quorum {
                signers: (1 << signers.len()) - 1,
                signatures: SVec::from_iter(env, signatures),
            },
        }
    }

    pub fn attest(&self, t: &guardian_registry::Transfer) -> Attestation {
        self.signed_by(t, &self.keys[..self.quorum])
    }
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

/// The contract as it is compiled for the tests, or with `WASM=<folder>` the file that would be deployed.
fn deploy(env: &Env, at: &Address, name: &str, native: impl Register, args: impl ConstructorArgs) {
    match std::env::var("WASM") {
        Ok(folder) => {
            let code = std::fs::read(std::format!("{folder}/{name}.wasm")).unwrap();
            env.register_at(at, &code[..], args)
        }
        Err(_) => env.register_at(at, native, args),
    };
}

fn group(env: &Env, council: &Address, tag: u8, n: u8, quorum: u32) -> Group {
    let mut keys: Vec<_> = (0..n)
        .map(|i| SigningKey::from_bytes(&[tag + i; 32]))
        .collect();
    keys.sort_by_key(|k| k.verifying_key().to_bytes());
    let public = keys
        .iter()
        .map(|k| BytesN::from_array(env, &k.verifying_key().to_bytes()));
    let public = SVec::from_iter(env, public);
    let config = guardian_registry::Config {
        council: council.clone(),
        max_validity: VALIDITY,
        recovery_delay: 30 * 86_400,
    };
    let at = Address::generate(env);
    deploy(
        env,
        &at,
        "guardian_registry",
        guardian_registry::GuardianRegistry,
        (config, public, quorum),
    );
    Group {
        registry: guardian_registry::GuardianRegistryClient::new(env, &at),
        keys,
        quorum: quorum as usize,
    }
}

pub fn env() -> Env {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.cost_estimate().disable_resource_limits();
    env.ledger().set_timestamp(START);
    env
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
        fee_min: FEE_MIN,
        fee_ppm: 1_000,
        stop_length: STOP_LENGTH,
        stop_pause: STOP_PAUSE,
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
        deploy(&env, &gateway, "gateway", Gateway, (config.clone(),));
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

    pub fn try_credit_as(
        &self,
        id: &BytesN<32>,
        to: &Address,
        units: i128,
        seen: &guardian_registry::Transfer,
    ) -> Tried<()> {
        let operators = self.operators.attest(seen);
        let cosigners = self.cosigners.attest(seen);
        self.gateway
            .try_credit(id, to, &units, &operators, &cosigners)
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
