//! What the tests of both contracts share.
//!
//! With `THRUPUT_GUEST=1` the same tests run the artifacts that `thruput build` made, and not the native code.

#![allow(clippy::unwrap_used, clippy::cast_possible_truncation)]

pub mod stellar;

use std::cell::RefCell;
use std::collections::HashSet;
use std::panic::UnwindSafe;
use std::path::PathBuf;
use stellar::{Bytes32, Decision, ESCROW};
use thruput_erc20_if::ERC20Client;
use thruput_sdk::genesis_addresses::ADDRESS_NATIVE_TOKEN;
use thruput_sdk::*;
use toketoke_thruput_bridge::{BridgeClient, Deposits, Settings as BridgeSettings};
use toketoke_thruput_client::{Settings as ClientSettings, StellarClient};

pub const DAY: u64 = 86_400_000_000_000;
/// A number of units that looks like one of XLM.
pub const XLM: i128 = 10_000_000;
/// 2100-01-01 in nanoseconds. Blocks start at the time of today and cannot go back.
pub const START: u64 = 4_102_444_800_000_000_000;

pub fn guest() -> bool {
    std::env::var_os("THRUPUT_GUEST").is_some()
}

fn artifact(name: &str) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| PathBuf::from("../target"), PathBuf::from);
    target.join("thruput").join(name)
}

pub struct World {
    pub env: TestEnvironmentHandle,
    pub client_code: SHA256Hash,
    pub bridge_code: SHA256Hash,
    pub client: ContractAddress,
    pub bridge: ContractAddress,
    now: RefCell<u64>,
    /// Who has coins already.
    funded: RefCell<HashSet<String>>,
}

pub fn client_settings() -> ClientSettings {
    ClientSettings {
        network: stellar::network(),
        quorum: 2,
        validators: stellar::validators().iter().map(stellar::public).collect(),
        since: stellar::CLOSED,
        ledger: 26_000,
        reading: 29_000,
    }
}

pub fn bridge_settings(client: ContractAddress) -> BridgeSettings {
    BridgeSettings {
        client,
        escrow: ESCROW,
        unpayable: vec![[0xa1; 32], [0xa2; 32]],
        minimum: 2 * XLM,
        maximum: 1_000 * XLM,
        burst: 1_000 * XLM,
        per_day: 2_400 * XLM,
        ceiling: 10_000 * XLM,
        smallest: XLM,
        deposits: Deposits {
            paid: 25_000,
            balance: 25_001,
            burn: 26_000,
            reading: 29_000,
            allowance: 25_002,
        },
    }
}

/// What everybody has of Thruput's coin.
pub const COINS: i64 = 1_000_000_000;

pub fn coin() -> ERC20Client {
    ERC20Client::new(&ADDRESS_NATIVE_TOKEN)
}

pub fn who(name: &str) -> ContractAddress {
    ContractAddress::named(name)
}

impl World {
    /// Both codes are there, no contract is.
    pub fn empty() -> Self {
        Self::on(TestEnvironment::no_cost())
    }

    fn on(env: TestEnvironmentHandle) -> Self {
        let (client_code, bridge_code) = if guest() {
            (
                env.setup_create_contract(&load_rv32_contract(artifact(
                    "toketoke_thruput_client.rv32a",
                ))),
                env.setup_create_contract(&load_rv32_contract(artifact(
                    "toketoke_thruput_bridge.rv32a",
                ))),
            )
        } else {
            (
                *toketoke_thruput_client::register_mock_contract(&env).as_hash(),
                *toketoke_thruput_bridge::register_mock_contract(&env).as_hash(),
            )
        };
        env.advance_block_at(TimePoint::from(START));
        let nobody = ContractAddress::new([0; 32]);
        Self {
            env,
            client_code,
            bridge_code,
            client: nobody,
            bridge: nobody,
            now: RefCell::new(START),
            funded: RefCell::default(),
        }
    }

    /// Both contracts, each set up in the transaction that deployed it.
    pub fn new() -> Self {
        Self::with(client_settings(), |_| {})
    }

    pub fn with(client: ClientSettings, change: impl FnOnce(&mut BridgeSettings)) -> Self {
        Self::empty().set_up(client, change, 0)
    }

    fn set_up(
        mut self,
        client: ClientSettings,
        change: impl FnOnce(&mut BridgeSettings),
        coins: i128,
    ) -> Self {
        self.fund("deployer");
        let code = self.client_code;
        let result = self.exactly("deployer", move || {
            let address = deploy_contract(&SHA256Hash::new([1; 32]), &code);
            coin().transfer(&address, coins);
            StellarClient::new(&address).set_up(&client);
            address
        });
        result.assert_success();
        self.client = result.assert_return_as();
        let mut settings = bridge_settings(self.client);
        change(&mut settings);
        let code = self.bridge_code;
        let result = self.exactly("deployer", move || {
            let address = deploy_contract(&SHA256Hash::new([2; 32]), &code);
            coin().transfer(&address, coins);
            BridgeClient::new(&address).set_up(&settings);
            address
        });
        result.assert_success();
        self.bridge = result.assert_return_as();
        self.pass(0);
        self
    }

    /// Both contracts on a network with Futurenet's prices. Each has enough for its settings and this much more.
    pub fn priced(more: i64) -> Self {
        let model = StorageCostModelXdr {
            ext: ExtensionPoint::_0,
            base_data_item_cost: 12_000,
            bytestring_cost_per_byte: 10,
            base_contract_deployment_cost: 0,
            contract_deployment_cost_per_byte: 0,
            auth_per_key_cost: 0,
            rcq_cost_per_entry: 0,
            replay_cache_cost_per_entry: 0,
            balance_cost: 1_234,
        };
        let world = Self::on(TestEnvironment::new(Some(&StorageCostModel::new(model))));
        let world = world.set_up(client_settings(), |_| {}, 10_000_000);
        for (name, address) in [("client", world.client), ("bridge", world.bridge)] {
            let free = world.coins(address) - i128::from(more);
            assert!(free >= 0, "{name} misses {free}");
            world
                .run_as(address, move || coin().transfer(&who("nobody"), free))
                .assert_success();
        }
        world.pass(0);
        world
    }

    /// As everybody should do it: allows the contract exactly this much, calls it, and takes the allowance away again. The
    /// coin's own contract then needs no deposit for it.
    pub fn paying<R>(
        &self,
        name: &str,
        contract: ContractAddress,
        units: i64,
        body: impl FnOnce() -> R + UnwindSafe,
    ) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        self.fund(name);
        self.exactly(name, move || {
            coin().adjust_allowance(&contract, units.into());
            let result = body();
            coin().delete_allowance(&contract);
            result
        })
    }

    fn fund(&self, name: &str) {
        if self.funded.borrow_mut().insert(name.to_owned()) {
            self.env.setup_grant_storage_tokens(&who(name), COINS);
        }
    }

    /// One transaction of `name` in the block that is open. It allows both contracts more than they take, and `name` has
    /// enough.
    pub fn run<R>(&self, name: &str, body: impl FnOnce() -> R + UnwindSafe) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        self.fund(name);
        let contracts = [self.client, self.bridge];
        self.exactly(name, move || {
            for contract in contracts {
                coin().adjust_allowance(&contract, 1_000_000);
            }
            body()
        })
    }

    /// Like `run`, without the allowance and the coins.
    pub fn exactly<R>(&self, name: &str, body: impl FnOnce() -> R + UnwindSafe) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        self.run_as(who(name), body)
    }

    fn run_as<R>(
        &self,
        who: ContractAddress,
        body: impl FnOnce() -> R + UnwindSafe,
    ) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        self.env.transact(|tx| tx.call(&who).run(body))
    }

    /// Like `run`, and ends the block.
    pub fn alone<R>(&self, name: &str, body: impl FnOnce() -> R + UnwindSafe) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        let result = self.run(name, body);
        self.pass(0);
        result
    }

    /// Ends the block. The next one is this many nanoseconds later.
    pub fn pass(&self, nanoseconds: u64) {
        *self.now.borrow_mut() += nanoseconds;
        self.env
            .advance_block_at(TimePoint::from(*self.now.borrow()));
    }

    pub fn stellar(&self) -> StellarClient {
        StellarClient::new(&self.client)
    }

    pub fn bridge(&self) -> BridgeClient {
        BridgeClient::new(&self.bridge)
    }

    pub fn submit(&self, decision: &Decision) -> TransactResult {
        let (client, decision) = (self.stellar(), decision.clone());
        self.alone("relayer", move || {
            let statements: Vec<&[u8]> = decision.statements.iter().map(Vec::as_slice).collect();
            client.submit(&decision.header, &statements, &decision.set, true);
        })
    }

    /// Makes the client know a ledger with these results.
    pub fn know(&self, sequence: u32, results: &[u8]) {
        self.submit(&stellar::decide(
            sequence,
            stellar::header(sequence, [6; 32], results),
        ))
        .assert_success();
    }

    pub fn view<R>(&self, body: impl FnOnce() -> R + UnwindSafe) -> R
    where
        R: WriteXDR + ReadXDROwned + 'static,
    {
        let result = self.exactly("reader", body);
        result.assert_success();
        result.assert_return_as()
    }

    pub fn coins(&self, owner: ContractAddress) -> i128 {
        self.view(move || coin().get_balance_of(&owner))
    }

    pub fn balance(&self, owner: ContractAddress) -> i128 {
        let token = ERC20Client::new(&self.bridge);
        self.view(move || token.get_balance_of(&owner))
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

/// A lock that the client knows the ledger of.
#[derive(Clone)]
pub struct Locked {
    pub sequence: u32,
    pub transaction: Bytes32,
    pub results: Vec<u8>,
    pub outcome: Vec<u8>,
}

impl Locked {
    pub fn new(sequence: u32, events: &[stellar_xdr::ContractEvent]) -> Self {
        let outcome = stellar::outcome(events);
        let transaction = [sequence.to_le_bytes()[0]; 32];
        let results = stellar::results(&[
            stellar::succeeded([0xfe; 32], b"another"),
            stellar::succeeded(transaction, &outcome),
        ]);
        Self {
            sequence,
            transaction,
            results,
            outcome,
        }
    }

    /// One lock, in a ledger that `world` learns about.
    pub fn one(
        world: &World,
        sequence: u32,
        id: u8,
        recipient: ContractAddress,
        units: i128,
    ) -> Self {
        let locked = Self::one_of(sequence, id, recipient, units);
        world.know(sequence, &locked.results);
        locked
    }

    /// One lock that no client knows yet.
    pub fn one_of(sequence: u32, id: u8, recipient: ContractAddress, units: i128) -> Self {
        Self::new(
            sequence,
            &[stellar::lock(ESCROW, [id; 32], *recipient, units)],
        )
    }

    pub fn mint(&self, bridge: &BridgeClient, index: u32) {
        bridge.mint(
            self.sequence,
            &self.transaction,
            &self.results,
            &self.outcome,
            index,
        );
    }
}
