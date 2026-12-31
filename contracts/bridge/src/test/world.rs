//! All contracts, the token and the simulated Bitcoin network.

use super::chain::{BITS, Chain, Id, Point, Tx, once, outside};
use crate::state::Bridge;
use crate::*;
use ed25519_dalek::{Signer, SigningKey};
use sha3::{Digest, Keccak256};
use soroban_sdk::testutils::{Address as _, EnvTestConfig, Ledger, Register};
use soroban_sdk::token::{StellarAssetClient, TokenClient};
use soroban_sdk::{ConstructorArgs, ConversionError, InvokeError, Vec as SVec};
use std::vec;
use std::vec::Vec;

pub const START: u64 = 1_800_000_000;
pub const FEE_MIN: i64 = 100;
pub const MIN: i64 = 10_000;
pub const REFUND: u32 = 40;
pub const RECOVER: u32 = 70;
pub const FRESH: u32 = 20;
pub const FINAL: u32 = 4;
pub const PATIENCE: u64 = 7_200;
pub const LARGE: i64 = 100_000_000;
pub const LARGE_DELAY: u64 = 21_600;
pub const WATCHERS: u32 = 10;
pub const STOP_LENGTH: u64 = 86_400;
pub const STOP_PAUSE: u64 = 7 * 86_400;
pub const VALIDITY: u64 = 86_400;
pub const QUORUM: u32 = 5;
pub const WINDOW: i64 = 300_000_000;
/// Units: 3 BTC at once, 25 a day, 100 in all.
pub const BURST: i128 = 30_000_000;
pub const PER_DAY: i128 = 250_000_000;
pub const CEILING: i128 = 1_000_000_000;

pub const REFUND_KEY: [u8; 20] = [9; 20];
pub const ANCHOR: (i64, [u8; 4]) = (0, [0x51, 0x02, 0x4e, 0x73]);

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

pub fn fee(units: i64) -> i64 {
    FEE_MIN.max(units / 1_000)
}

#[soroban_sdk::contract]
pub struct Wallet;
#[soroban_sdk::contractimpl]
impl Wallet {}

pub struct World {
    pub env: Env,
    pub spv: bitcoin_client::BitcoinClientClient<'static>,
    pub bridge: BridgeContractClient<'static>,
    pub issuer: issuer::IssuerClient<'static>,
    pub token: TokenClient<'static>,
    pub relayer: Address,
    pub registry: guardian_registry::GuardianRegistryClient<'static>,
    pub guardians: Vec<SigningKey>,
    pub stranger: Address,
    pub treasury: Address,
    pub chain: Chain,
    pub version: u32,
    used: u64,
}

pub fn config(env: &Env) -> Config {
    let a = || Address::generate(env);
    Config {
        spv: a(),
        token: a(),
        issuer: a(),
        registry: a(),
        treasury: env.register(Wallet, ()),
        relayer: a(),
        council: a(),
        cosigner_council: a(),
        watchers: SVec::from_iter(env, (0..WATCHERS).map(|_| a())),
        bitcoin_network: BytesN::from_array(env, &[0x5b; 32]),
        min_confirmations: 2,
        final_confirmations: FINAL,
        fresh: FRESH,
        refund_after: REFUND,
        recover_after: RECOVER,
        max_lag: 6 * 3600,
        min_amount: MIN,
        min_coin: MIN,
        fee_ppm: 1_000,
        fee_min: FEE_MIN,
        window_sats: WINDOW,
        window: 86_400,
        large_sats: LARGE,
        large_delay: LARGE_DELAY,
        patience: PATIENCE,
        stop_length: STOP_LENGTH,
        stop_pause: STOP_PAUSE,
    }
}

/// Five of seven, two of three, and two of three. Different for each version.
pub fn keys(env: &Env, version: u32) -> Keys {
    let group = |tag: u8, n: u8| {
        let mut b = Bytes::new(env);
        for i in 0..n {
            b.append(&Bytes::from_array(env, &[2 + (i & 1)]));
            b.append(&Bytes::from_array(env, &[tag + 16 * version as u8 + i; 32]));
        }
        b
    };
    let (operators, cosigners, recovery) = (group(0, 7), group(7, 3), group(10, 3));
    Keys {
        quorum: 5,
        operators,
        cosign: 2,
        cosigners,
        recover: 2,
        recovery,
    }
}

pub fn guardians(n: u8) -> Vec<SigningKey> {
    let mut keys: Vec<_> = (1..=n).map(|i| SigningKey::from_bytes(&[i; 32])).collect();
    keys.sort_by_key(|k| k.verifying_key().to_bytes());
    keys
}

/// The contract as it is compiled for the tests, or with `WASM=<folder>` the file
/// that would be deployed. Every test can run against those.
pub fn deploy(
    env: &Env,
    at: &Address,
    name: &str,
    native: impl Register,
    args: impl ConstructorArgs,
) {
    match std::env::var("WASM") {
        Ok(folder) => {
            let code = std::fs::read(std::format!("{folder}/{name}.wasm")).unwrap();
            env.register_at(at, &code[..], args)
        }
        Err(_) => env.register_at(at, native, args),
    };
}

/// What a test may choose before anything is deployed.
pub struct Setup {
    pub config: Config,
    pub keys: Keys,
    pub bridge: Address,
}

impl World {
    pub fn new() -> Self {
        Self::with(|_, _| ())
    }

    pub fn with(change: impl FnOnce(&Env, &mut Setup)) -> Self {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();
        env.cost_estimate().budget().reset_unlimited();
        env.cost_estimate().disable_resource_limits();
        env.ledger().set_timestamp(START);
        let chain = Chain::new(START as u32 - 600);
        let params = bitcoin_client::Params {
            pow_limit_bits: BITS,
            retarget: false,
            challenge: Bytes::new(&env),
        };
        let period = bitcoin_client::Period {
            bits: BITS,
            first_time: 0,
        };
        let genesis = Bytes::from_array(&env, &chain.blocks[0].header);

        let mut config = config(&env);
        deploy(
            &env,
            &config.spv,
            "bitcoin_client",
            bitcoin_client::BitcoinClient,
            (params, 0u32, genesis, period),
        );
        config.token = env
            .register_stellar_asset_contract_v2(Address::generate(&env))
            .address();
        let mut setup = Setup {
            config,
            keys: keys(&env, 0),
            bridge: Address::generate(&env),
        };
        change(&env, &mut setup);
        let Setup {
            config,
            keys,
            bridge,
        } = setup;

        let guardians = guardians(7);
        let registry = guardian_registry::Config {
            council: config.council.clone(),
            max_validity: VALIDITY,
            recovery_delay: 30 * 86_400,
        };
        let public = guardians
            .iter()
            .map(|k| BytesN::from_array(&env, &k.verifying_key().to_bytes()));
        let public = SVec::from_iter(&env, public);
        deploy(
            &env,
            &config.registry,
            "guardian_registry",
            guardian_registry::GuardianRegistry,
            (registry, public, QUORUM),
        );
        let token = config.token.clone();
        let rules = issuer::Rules {
            bridge: bridge.clone(),
            token: token.clone(),
            burst: BURST,
            per_day: PER_DAY,
            ceiling: CEILING,
        };
        deploy(&env, &config.issuer, "issuer", issuer::Issuer, (rules,));
        deploy(
            &env,
            &bridge,
            "bridge",
            BridgeContract,
            (config.clone(), keys),
        );
        StellarAssetClient::new(&env, &token).set_admin(&config.issuer);
        World {
            spv: bitcoin_client::BitcoinClientClient::new(&env, &config.spv),
            bridge: BridgeContractClient::new(&env, &bridge),
            issuer: issuer::IssuerClient::new(&env, &config.issuer),
            token: TokenClient::new(&env, &token),
            stranger: Address::generate(&env),
            relayer: config.relayer,
            registry: guardian_registry::GuardianRegistryClient::new(&env, &config.registry),
            guardians,
            treasury: config.treasury,
            chain,
            version: 0,
            used: 0,
            env,
        }
    }

    fn unused(&mut self) -> u64 {
        self.used += 1;
        self.used
    }

    // Bitcoin

    /// Money from outside, to spend once.
    pub fn fresh_coin(&mut self) -> Point {
        outside(self.unused())
    }

    /// Mines the wanted transactions, signed by whoever has to.
    pub fn mine(&mut self, txs: &[Tx]) {
        for t in txs {
            self.chain.sign(t.clone(), 0);
        }
        self.chain.clock = self.env.ledger().timestamp() as u32;
        self.chain.mine(txs);
        self.relay(self.chain.height() - 1);
    }

    pub fn mine_empty(&mut self, n: u32) {
        (0..n).for_each(|_| self.mine(&[]));
    }

    /// Mines and buries a transaction. Fails if a miner could not.
    pub fn bury(&mut self, tx: &Tx) {
        self.mine(std::slice::from_ref(tx));
        assert!(self.chain.confirmations(&tx.id()) == 1, "not minable");
        self.mine_empty(FINAL - 1);
    }

    /// Replaces the last `depth` blocks by one more, with `pick` choosing the
    /// content of each.
    pub fn reorg(&mut self, depth: u32, mut pick: impl FnMut(&Chain) -> Vec<Tx>) {
        self.chain.rewind(depth);
        let fork = self.chain.height();
        for _ in 0..=depth {
            let txs = pick(&self.chain);
            self.chain.mine(&txs);
        }
        self.relay(fork);
    }

    fn relay(&self, fork: u32) {
        let mut headers = Bytes::new(&self.env);
        for b in &self.chain.blocks[fork as usize + 1..] {
            headers.append(&Bytes::from_array(&self.env, &b.header));
        }
        let now = self.env.ledger().timestamp();
        self.env
            .ledger()
            .set_timestamp(now.max(self.chain.time() as u64));
        self.spv.submit(&fork, &headers, &SVec::new(&self.env));
    }

    pub fn wait(&self, seconds: u64) {
        self.env
            .ledger()
            .set_timestamp(self.env.ledger().timestamp() + seconds);
    }

    // Arguments

    pub fn b(&self, raw: &[u8]) -> Bytes {
        Bytes::from_slice(&self.env, raw)
    }

    pub fn point(&self, (id, n): &Point) -> BytesN<36> {
        BytesN::from_array(&self.env, &flat(&(*id, *n)))
    }

    /// Outpoints in the order the bridge wants them.
    pub fn points(&self, list: &[Point]) -> Bytes {
        let mut all: Vec<[u8; 36]> = list.iter().map(flat).collect();
        all.sort();
        self.b(&all.concat())
    }

    pub fn ids(&self, list: &[BytesN<32>]) -> Bytes {
        let mut all: Vec<[u8; 32]> = list.iter().map(BytesN::to_array).collect();
        all.sort();
        self.b(&all.concat())
    }

    pub fn proof(&self, id: &Id) -> Proof {
        let (height, header, index, siblings) = self.chain.proof(id);
        Proof {
            height,
            header: BytesN::from_array(&self.env, &header),
            index,
            siblings: self.b(&siblings),
        }
    }

    // Into Stellar

    pub fn user(&self) -> Address {
        self.env.register(Wallet, ())
    }

    pub fn terms(&self, version: u32, to: &Address) -> Terms {
        Terms {
            version,
            to: to.clone(),
            salt: 7,
            refund: BytesN::from_array(&self.env, &REFUND_KEY),
        }
    }

    /// A payment to the deposit address of `to`, as output 1.
    pub fn deposit(&mut self, to: &Address, sats: i64) -> Tx {
        let spk = self
            .bridge
            .deposit_address(&self.terms(self.version, to))
            .1
            .to_array()
            .to_vec();
        Tx::new(
            vec![self.fresh_coin()],
            vec![(777, vec![0, 0x14, 9]), (sats, spk)],
        )
    }

    pub fn try_credit(&self, version: u32, to: &Address, tx: &Tx) -> Tried<()> {
        self.credit_terms(&self.terms(version, to), tx)
    }

    pub fn credit_terms(&self, terms: &Terms, tx: &Tx) -> Tried<()> {
        self.credit_with(terms, tx, &self.attest(&self.seen(&terms.to, tx)))
    }

    pub fn credit_with(&self, terms: &Terms, tx: &Tx, a: &Attestation) -> Tried<()> {
        self.bridge
            .try_credit(terms, &self.b(&tx.raw()), &1, &self.proof(&tx.id()), a)
    }

    /// What an honest guardian reads on its own nodes. Shares nothing with the
    /// bridge.
    pub fn seen(&self, to: &Address, tx: &Tx) -> guardian_registry::Transfer {
        let b = |h: Id| BytesN::from_array(&self.env, &h);
        let network = self.bridge.config().bitcoin_network;
        let nothing: Id = Keccak256::digest([]).into();
        let kind = Keccak256::digest(b"Asset(bytes32 network,bytes token)");
        let asset = [&kind[..], &network.to_array(), &nothing].concat();
        guardian_registry::Transfer {
            source: guardian_registry::SourceEvent {
                network,
                emitter: b(once(&tx.outputs[1].1)),
                id: b(tx.id()),
                index: 1,
            },
            asset: b(Keccak256::digest(asset).into()),
            amount: u128::try_from(tx.outputs[1].0).unwrap(),
            recipient: to.clone(),
            guardian_set: self.registry.current_set(),
            expiry: (self.env.ledger().timestamp() / 43_200 + 2) * 43_200,
        }
    }

    /// Signed by the first five.
    pub fn attest(&self, t: &guardian_registry::Transfer) -> Attestation {
        let digest = self.registry.digest(t).to_array();
        let message = once(&[&b"Stellar Signed Message:\n"[..], &digest].concat());
        let signatures = self.guardians[..QUORUM as usize]
            .iter()
            .map(|k| BytesN::from_array(&self.env, &k.sign(&message).to_bytes()));
        let signatures = SVec::from_iter(&self.env, signatures);
        let quorum = Quorum {
            signers: (1 << QUORUM) - 1,
            signatures,
        };
        Attestation {
            guardian_set: t.guardian_set,
            expiry: t.expiry,
            quorum,
        }
    }

    pub fn try_refuse(&self, version: u32, to: &Address, tx: &Tx) -> Tried<BytesN<32>> {
        self.bridge.try_refuse(
            &self.terms(version, to),
            &self.b(&tx.raw()),
            &1,
            &self.proof(&tx.id()),
        )
    }

    /// Mints to a new user for a buried deposit. Returns the user and the coin.
    pub fn funded(&mut self, sats: i64) -> (Address, Point) {
        let user = self.user();
        let tx = self.deposit(&user, sats);
        self.bury(&tx);
        self.try_credit(self.version, &user, &tx).unwrap().unwrap();
        (user, (tx.id(), 1))
    }

    /// A transaction that a miner has seen.
    pub fn tx(&self, id: &Id) -> Tx {
        let signed = self.chain.signed.iter().find(|s| s.tx.id() == *id);
        signed.unwrap().tx.clone()
    }

    /// Lists coins that no deposit made.
    pub fn capital(&mut self, sats: &[i64]) -> Vec<Point> {
        let spk = self.vault();
        let tx = Tx::new(
            vec![self.fresh_coin()],
            sats.iter().map(|s| (*s, spk.clone())).collect(),
        );
        self.bury(&tx);
        self.try_list(self.version, &tx).unwrap().unwrap();
        (0..sats.len() as u32).map(|n| (tx.id(), n)).collect()
    }

    pub fn try_list(&self, version: u32, tx: &Tx) -> Tried<()> {
        let mut all = SVec::new(&self.env);
        (0..tx.outputs.len() as u32).for_each(|i| all.push_back(i));
        self.bridge
            .try_list(&self.b(&tx.raw()), &all, &version, &self.proof(&tx.id()))
    }

    pub fn vault(&self) -> Vec<u8> {
        self.bridge
            .vault(&self.version)
            .script_pubkey
            .to_array()
            .to_vec()
    }

    // Out of Stellar

    /// A payout script nobody else uses.
    pub fn script(&mut self) -> Vec<u8> {
        [
            &[0, 0x14, 0xaa, 0xaa][..],
            &[0; 10],
            &self.unused().to_be_bytes(),
        ]
        .concat()
    }

    pub fn salt(&mut self) -> BytesN<32> {
        let mut s = [0; 32];
        s[..8].copy_from_slice(&self.unused().to_be_bytes());
        BytesN::from_array(&self.env, &s)
    }

    pub fn request(&mut self, owner: &Address, units: i64) -> (BytesN<32>, Vec<u8>) {
        let (script, salt) = (self.script(), self.salt());
        (
            self.bridge.request(owner, &salt, &units, &self.b(&script)),
            script,
        )
    }

    pub fn try_approve(&self, coins: &[Point], ids: &[BytesN<32>]) -> Tried<BytesN<32>> {
        self.bridge
            .try_approve(&self.relayer, &self.points(coins), &self.ids(ids))
    }

    pub fn approve(&self, coins: &[Point], ids: &[BytesN<32>]) -> Tx {
        self.recorded(&self.try_approve(coins, ids).unwrap().unwrap())
    }

    pub fn relocate(&self, coins: &[Point], parts: u32) -> Tx {
        self.recorded(&self.bridge.relocate(&self.points(coins), &parts))
    }

    /// The transaction on record, checked against its id.
    pub fn recorded(&self, txid: &BytesN<32>) -> Tx {
        let tx = Tx::read(
            &self
                .bridge
                .order(txid)
                .unwrap()
                .raw
                .iter()
                .collect::<Vec<u8>>(),
        );
        assert_eq!(txid.to_array(), tx.id());
        tx
    }

    pub fn try_settle(&self, tx: &Tx) -> Tried<()> {
        self.bridge.try_settle(
            &BytesN::from_array(&self.env, &tx.id()),
            &self.proof(&tx.id()),
        )
    }

    /// Mines, buries and settles a recorded transaction.
    pub fn finish(&mut self, tx: &Tx) {
        self.bury(tx);
        self.try_settle(tx).unwrap().unwrap();
    }

    pub fn try_report(&self, tx: &Tx, input: u32) -> Tried<()> {
        self.bridge
            .try_report(&self.b(&tx.raw()), &input, &self.proof(&tx.id()))
    }

    pub fn rotate(&mut self) {
        self.version = self.bridge.rotate(&keys(&self.env, self.version + 1));
    }

    // Looking

    /// Looks at the bridge's storage directly, in one go.
    pub fn inside<T>(&self, f: impl FnOnce(&Bridge) -> T) -> T {
        self.env
            .as_contract(&self.bridge.address, || f(&Bridge::load(&self.env)))
    }

    pub fn state(&self, o: &Point) -> Option<Coin> {
        self.bridge.coin(&self.point(o)).map(|c| c.state)
    }

    pub fn stage(&self, id: &BytesN<32>) -> Stage {
        self.bridge.withdrawal(id).unwrap().stage
    }

    pub fn balance(&self, who: &Address) -> i64 {
        self.token.balance(who) as i64
    }

    /// Tokens of open requests.
    pub fn escrow(&self) -> i64 {
        self.balance(&self.bridge.address) - self.fees()
    }

    /// Collected fees, in units.
    pub fn fees(&self) -> i64 {
        self.bridge.books().fees / 10
    }

    pub fn surplus(&self) -> i64 {
        let b = self.bridge.books();
        b.reserve - b.issued - b.owed
    }
}

fn flat((id, n): &Point) -> [u8; 36] {
    [&id[..], &n.to_le_bytes()].concat().try_into().unwrap()
}
