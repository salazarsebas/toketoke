//! The Ethereum client and the vault contract against a node that this test starts. It needs `anvil`, so
//! `vaults/ethereum/test.sh` runs it.

#![allow(clippy::unwrap_used)]

use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use toketoke_chains::{
    ethereum::Ethereum,
    vault::{Call, Courier, Error, Fate, Groups, Prepared, Release, Route, Vault, word},
};

#[allow(dead_code)]
mod common;

use common::{DELAY, Holders, QUIET, Words, hand_on, refundable_by, refused, sweep};

const ARTIFACT: &str = include_str!("../../../vaults/ethereum/artifact.json");
/// The first key of anvil, which everybody knows. Our account.
const KEY: &str = "ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
/// Anvil's second account, which the node signs for. It makes the vault and plays the users.
const USER: &str = "0x70997970C51812dc3A010C7d01b50e0d17dc79C8";
const UNIT: u128 = 100_000_000_000;

struct Node {
    process: Child,
    url: String,
    http: reqwest::Client,
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Node {
    async fn start() -> Node {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // Blocks keep coming, and the one before the last two counts as final. The rules are those of Sepolia, where a
        // new account or storage slot takes much more gas than before (EIP-8037).
        let process = Command::new("anvil")
            .args(["--port", &port.to_string(), "--block-time", "1"])
            .args(["--hardfork", "amsterdam"])
            .args(["--slots-in-an-epoch", "1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let node = Node {
            process,
            url: format!("http://127.0.0.1:{port}"),
            http: reqwest::Client::new(),
        };
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "eth_chainId", "params": [] });
        until(async || node.http.post(&node.url).json(&request).send().await.ok()).await;
        node
    }

    async fn call(&self, method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = self.http.post(&self.url).json(&request).send();
        let mut reply: Value = response.await.unwrap().json().await.unwrap();
        assert!(reply.get("error").is_none(), "{method}: {reply}");
        reply["result"].take()
    }

    /// Sends a transaction of the user and returns its receipt.
    async fn send(&self, mut transaction: Value) -> Value {
        transaction["from"] = json!(USER);
        let hash = self.call("eth_sendTransaction", json!([transaction])).await;
        let receipt = until(async || {
            let receipt = self.call("eth_getTransactionReceipt", json!([hash])).await;
            (!receipt.is_null()).then_some(receipt)
        })
        .await;
        assert_eq!(receipt["status"], "0x1");
        receipt
    }

    async fn pay(&self, to: &str, units: u128) {
        let value = format!("{:#x}", units * UNIT);
        self.send(json!({ "to": to, "value": value })).await;
    }

    async fn balance(&self, address: &str) -> u128 {
        let balance = self
            .call("eth_getBalance", json!([address, "latest"]))
            .await;
        u128::from_str_radix(&balance.as_str().unwrap()[2..], 16).unwrap()
    }
}

async fn until<T>(mut ask: impl AsyncFnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(answer) = ask().await {
            return answer;
        }
        assert!(Instant::now() < end, "waited a minute for nothing");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The constructor's one argument, a struct with the encoded groups.
fn settings(route: &Route, groups: &Groups) -> Vec<u8> {
    let count = |n: usize| word(n.try_into().unwrap());
    let encoded = groups.encode().unwrap();
    let head = [
        count(32),
        route.stellar,
        route.gateway,
        // Nine words, and then the groups.
        count(9 * 32),
        word(10_000),
        word(10_000_000),
        word(20_000_000),
        word(100_000_000),
        word(QUIET),
        word(DELAY),
        count(encoded.len()),
    ];
    let mut out = [head.concat(), encoded].concat();
    out.resize(out.len().next_multiple_of(32), 0);
    out
}

async fn applied(vault: &Ethereum, tx: &Prepared) {
    let fate = until(async || {
        let fate = vault.send(tx).await.unwrap();
        (fate != Fate::Open).then_some(fate)
    })
    .await;
    assert_eq!(fate, Fate::Applied);
}

fn gas(receipt: &Value) -> u64 {
    u64::from_str_radix(&receipt["gasUsed"].as_str().unwrap()[2..], 16).unwrap()
}

#[tokio::test]
#[ignore = "needs anvil"]
async fn coins_go_in_and_out() {
    let node = Node::start().await;
    let [guardians, _] = Holders::both();
    let mut route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: word(31337),
        vault: [0; 32],
        coin: Vec::new(),
    };
    let artifact: Value = serde_json::from_str(ARTIFACT).unwrap();
    let code = artifact["bytecode"].as_str().unwrap();
    let data = format!(
        "{code}{}",
        hex::encode(settings(&route, &guardians.groups()))
    );
    let made = node.send(json!({ "data": data })).await;
    let address = made["contractAddress"].as_str().unwrap().to_owned();
    route.vault[12..].copy_from_slice(&hex::decode(&address[2..]).unwrap());
    let start = u64::from_str_radix(&made["blockNumber"].as_str().unwrap()[2..], 16).unwrap();

    let key = hex::decode(KEY).unwrap().try_into().unwrap();
    let vault = Ethereum::new(&node.url, route.clone(), start, Some(key)).unwrap();
    assert_eq!(vault.network().await.unwrap(), route.network);
    let read = vault.guardians().await.unwrap();
    assert_eq!((read.set, read.groups), (1, guardians.groups()));
    assert!(vault.funds().await.unwrap().0 > 0);

    let commit = route.commit(7, &toketoke_bitcoin::script::Party::Contract([3; 32]));
    let deposit_address = vault.show_address(&vault.deposit_address(&commit));
    assert_eq!(
        vault.parse_address(&deposit_address),
        Some(vault.deposit_address(&commit))
    );
    // The contract computes the same address.
    // `depositAddress(bytes32)`.
    let data = format!("0x31eecaf4{}", hex::encode(commit));
    let answer = node
        .call(
            "eth_call",
            json!([{ "to": address, "data": data }, "latest"]),
        )
        .await;
    assert_eq!(
        answer.as_str().unwrap()[26..],
        deposit_address[2..].to_lowercase()
    );

    // Two deposits to the same address, one after the other.
    let mut cursor = None;
    let mut seen = Vec::new();
    for (number, units) in [(0, 3_000_000), (1, 4_000_000)] {
        node.pay(&deposit_address, units).await;
        let waiting = vault.waiting(&[commit, [9; 32]]).await.unwrap();
        assert_eq!(waiting, [u64::try_from(units).unwrap(), 0]);
        let call = sweep(&vault, &guardians, commit, number).await;
        let tx = vault.prepare(&call).await.unwrap();
        assert_eq!(vault.send(&tx).await.unwrap(), Fate::Open);
        applied(&vault, &tx).await;
        let receipt = node.call("eth_getTransactionReceipt", json!([tx.tx])).await;
        println!("sweep: {} gas", gas(&receipt));
        let deposit = until(async || {
            let (found, next) = vault.deposits(&[], cursor.as_deref()).await.unwrap();
            cursor = Some(next);
            found.into_iter().next()
        })
        .await;
        assert_eq!(deposit.id, word(number.into()));
        assert_eq!(deposit.commit, commit);
        assert_eq!(u128::from(deposit.units), units);
        assert_eq!(deposit.tx, tx.tx);
        assert_eq!(
            vault.deposit(&deposit.id, &tx.tx).await.unwrap(),
            Some(deposit.clone())
        );
        assert_eq!(vault.deposit(&word(99), &tx.tx).await.unwrap(), None);
        seen.push(deposit);
    }
    assert_eq!(vault.held().await.unwrap(), 7_000_000);
    assert_eq!(vault.waiting(&[commit]).await.unwrap(), [0]);

    // Nobody has used this address, so the release also pays for the new account.
    let recipient = "0x00000000000000000000000000000000000aBCdE";
    let release = Release {
        id: [6; 32],
        recipient: vault.parse_address(recipient).unwrap(),
        units: 5_000_000,
    };
    let signatures = guardians.sign(&route.release(&release, 1));
    let too_few = Call::Release {
        release: release.clone(),
        signatures: signatures[..4].to_vec(),
    };
    refused(vault.prepare(&too_few).await, "signatures of a group");
    let call = Call::Release {
        release: release.clone(),
        signatures,
    };
    let tx = vault.prepare(&call).await.unwrap();
    assert!(!vault.released(&release.id).await.unwrap());
    applied(&vault, &tx).await;
    assert_eq!(node.balance(recipient).await, 5_000_000 * UNIT);
    let receipt = node.call("eth_getTransactionReceipt", json!([tx.tx])).await;
    println!("release: {} gas", gas(&receipt));
    until(async || vault.released(&release.id).await.unwrap().then_some(())).await;
    let second = vault.prepare(&call).await;
    assert!(
        matches!(&second, Err(Error::Refused(why)) if why.contains("AlreadyPaid")),
        "{second:?}"
    );

    // A fee limit that blocks have outgrown: the nonce is spent on nothing, and the transaction is dead.
    node.pay(&deposit_address, 20_000).await;
    let sweep = sweep(&vault, &guardians, commit, 2).await;
    let stuck = vault.prepare(&sweep).await.unwrap();
    node.call("anvil_setNextBlockBaseFeePerGas", json!(["0xba43b7400"]))
        .await;
    let fate = until(async || {
        let fate = vault.send(&stuck).await.unwrap();
        (fate != Fate::Open).then_some(fate)
    })
    .await;
    assert_eq!(fate, Fate::Dead);
    let again = vault.prepare(&sweep).await.unwrap();
    applied(&vault, &again).await;

    // Coins that were never swept go back to the address that their commit names, and to no other.
    let refund = vault.parse_address(USER).unwrap();
    let (inner, commit) = refundable_by(&vault, &refund);
    let at = vault.show_address(&vault.deposit_address(&commit));
    node.pay(&at, 5_000).await;
    let back = vault.refund(&inner, &refund);
    let mut stolen = back.clone();
    stolen["from"] = json!(vault.account());
    let request =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "eth_call", "params": [stolen, "latest"] });
    let answer = node.http.post(&node.url).json(&request).send().await;
    let answer: Value = answer.unwrap().json().await.unwrap();
    assert!(
        answer["error"]["message"]
            .as_str()
            .unwrap()
            .contains("revert")
    );
    let held = node.balance(&address).await;
    node.send(back).await;
    assert_eq!(vault.waiting(&[commit]).await.unwrap(), [0]);
    assert_eq!(node.balance(&at).await, 0);
    assert_eq!(node.balance(&address).await, held);

    let settle = async |call| applied(&vault, &vault.prepare(&call).await.unwrap()).await;
    let words = Words {
        expired: "BadExpiry",
        not_quiet: "NotQuiet",
        too_early: "TooEarly",
        again: "AlreadyPending",
    };
    let to = vault.parse_address(recipient).unwrap();
    hand_on(&vault, settle, async || {}, to, 20_000, words).await;
}

#[tokio::test]
#[ignore = "needs anvil"]
async fn contracts_that_take_no_coins() {
    let node = Node::start().await;
    let route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: word(31337),
        // An address without coins, like a vault before its first deposit.
        vault: word(0xbeef),
        coin: Vec::new(),
    };
    let vault = Ethereum::new(&node.url, route, 0, None).unwrap();
    assert!(vault.accepts(&word(0xcafe)).await.unwrap());
    // Each runtime code, behind the same code that only returns it.
    let cases = [
        ("00", true),
        ("60006000fd", false),
        ("5b600056", false),
        ("fe", false),
    ];
    for (runtime, takes) in cases {
        let data = format!(
            "0x60{0:02x}600c60003960{0:02x}6000f3{runtime}",
            runtime.len() / 2
        );
        let made = node.send(json!({ "data": data })).await;
        let address = made["contractAddress"].as_str().unwrap();
        let recipient = vault.parse_address(address).unwrap();
        assert_eq!(vault.accepts(&recipient).await.unwrap(), takes, "{runtime}");
    }
}
