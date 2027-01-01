//! What the tests of both contracts share.
//!
//! With `THRUPUT_GUEST=1` the same tests run the artifacts that `thruput build` made, and not the native code.

#![allow(clippy::unwrap_used, clippy::cast_possible_truncation)]

pub mod stellar;

use std::cell::RefCell;
use std::panic::UnwindSafe;
use std::path::PathBuf;
use stellar::{Bytes32, Decision, ESCROW};
use thruput_erc20_if::ERC20Client;
use thruput_sdk::*;
use toketoke_thruput_bridge::{BridgeClient, Settings as BridgeSettings};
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
}

pub fn client_settings() -> ClientSettings {
    ClientSettings {
        network: stellar::network(),
        quorum: 2,
        validators: stellar::validators().iter().map(stellar::public).collect(),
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
    }
}

pub fn who(name: &str) -> ContractAddress {
    ContractAddress::named(name)
}

impl World {
    /// Both codes are there, no contract is.
    pub fn empty() -> Self {
        let env = TestEnvironment::no_cost();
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
        }
    }

    /// Both contracts, each set up in the transaction that deployed it.
    pub fn new() -> Self {
        Self::with(client_settings(), |_| {})
    }

    pub fn with(client: ClientSettings, change: impl FnOnce(&mut BridgeSettings)) -> Self {
        let mut world = Self::empty();
        let code = world.client_code;
        let result = world.run("deployer", move || {
            let address = deploy_contract(&SHA256Hash::new([1; 32]), &code);
            StellarClient::new(&address).set_up(&client);
            address
        });
        result.assert_success();
        world.client = result.assert_return_as();
        let mut settings = bridge_settings(world.client);
        change(&mut settings);
        let code = world.bridge_code;
        let result = world.run("deployer", move || {
            let address = deploy_contract(&SHA256Hash::new([2; 32]), &code);
            BridgeClient::new(&address).set_up(&settings);
            address
        });
        result.assert_success();
        world.bridge = result.assert_return_as();
        world.pass(0);
        world
    }

    /// One transaction of `name` in the block that is open.
    pub fn run<R>(&self, name: &str, body: impl FnOnce() -> R + UnwindSafe) -> TransactResult
    where
        R: WriteXDR + 'static,
    {
        self.env.transact(|tx| tx.call(&who(name)).run(body))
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
        let result = self.run("reader", body);
        result.assert_success();
        result.assert_return_as()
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
        let locked = Self::new(
            sequence,
            &[stellar::lock(ESCROW, [id; 32], *recipient, units)],
        );
        world.know(sequence, &locked.results);
        locked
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
