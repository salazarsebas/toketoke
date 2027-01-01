//! The vault of `vaults/starknet` on a devnet of its own, through our client and our deploy tool. Needs
//! `starknet-devnet` and `bun` on the PATH: `vaults/starknet/test.sh`.

#![allow(clippy::unwrap_used)]

use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toketoke_chains::{
    starknet::Starknet,
    vault::{Call, Courier, Error, Fate, Group, Release, Route, Vault, word},
};

#[allow(dead_code)]
mod common;

use common::{DELAY, Holders, QUIET, Words, hand_on, refundable_by, sweep};

const STRK: &str = "04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d";
/// Of our account on the devnet, which guards nothing.
const KEY: &str = "000000000000000000000000000000000000000000000000000000000000beef";
const UNIT: u128 = 100_000_000_000;
/// Makes the vault with the tool of the deployment and prints what it returns.
const DEPLOY: &str = r#"
import { starknet } from "./src/vaults/starknet.ts";
const [rpc, key, rules] = process.argv.slice(1);
const read = JSON.parse(rules);
const bytes = (hex) => Buffer.from(hex, "hex");
for (const name of ["stellar", "gateway"]) read[name] = bytes(read[name]);
for (const name of ["operators", "cosigners", "recovery"]) read[name] = read[name].map(bytes);
for (const name of ["minimum", "maximum", "burst", "perDay", "quiet", "delay"]) read[name] = BigInt(read[name]);
await starknet.fund(rpc, starknet.account(key), 10_000_000_000n);
const made = await starknet.deploy({ rpc, key, rules: read });
const again = await starknet.deploy({ rpc, key, rules: read });
if (again.address !== made.address || again.start !== made.start) throw new Error("not the same vault");
console.log(JSON.stringify({ vault: made.vault.toString("hex"), network: made.network.toString("hex"), start: made.start }));
"#;

/// Sends nearly all coins of our account to somebody else.
const SPEND: &str = r#"
import { Account, RpcProvider } from "starknet";
import { starknet } from "./src/vaults/starknet.ts";
const [nodeUrl, key, coin] = process.argv.slice(1);
const provider = new RpcProvider({ nodeUrl });
const address = starknet.account(key);
const account = new Account({ provider, address, signer: `0x${key}`, cairoVersion: "1" });
const [balance] = await provider.callContract({ contractAddress: coin, entrypoint: "balance_of", calldata: [address] });
const transfer = (amount) => ({ contractAddress: coin, entrypoint: "transfer", calldata: ["0xabc", amount.toString(), "0"] });
const { overall_fee } = await account.estimateInvokeFee(transfer(1n));
const { transaction_hash } = await account.execute(transfer(BigInt(balance) - 2n * overall_fee));
const receipt = await provider.waitForTransaction(transaction_hash, { retryInterval: 200 });
if (!receipt.isSuccess()) throw new Error("the transfer failed");
"#;

/// Has our account send a call, as a wallet would.
const SEND: &str = r#"
import { Account, RpcProvider } from "starknet";
import { starknet } from "./src/vaults/starknet.ts";
const [nodeUrl, key, call] = process.argv.slice(1);
const provider = new RpcProvider({ nodeUrl });
const address = starknet.account(key);
const account = new Account({ provider, address, signer: `0x${key}`, cairoVersion: "1" });
const { transaction_hash } = await account.execute(JSON.parse(call));
const receipt = await provider.waitForTransaction(transaction_hash, { retryInterval: 200 });
if (!receipt.isSuccess()) throw new Error("the call failed");
"#;

/// Stopped when the test ends, however it ends.
struct Devnet {
    process: Child,
    url: String,
}

impl Drop for Devnet {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Devnet {
    async fn start() -> Self {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let process = Command::new("starknet-devnet")
            .args(["--port", &port.to_string()])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let devnet = Self {
            process,
            url: format!("http://127.0.0.1:{port}"),
        };
        let alive = format!("{}/is_alive", devnet.url);
        for _ in 0..100 {
            if reqwest::get(&alive).await.is_ok() {
                return devnet;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no devnet");
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = reqwest::Client::new()
            .post(&self.url)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        let answer: Value = serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
        assert!(answer["error"].is_null(), "{answer}");
        answer["result"].clone()
    }

    async fn mint(&self, address: &str, units: u64) {
        let amount = u128::from(units) * UNIT;
        // Too large for a JSON number of `serde_json`, which the devnet reads as it is written.
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"devnet_mint","params":{{"address":"{address}","amount":{amount},"unit":"FRI"}}}}"#
        );
        let response = reqwest::Client::new()
            .post(&self.url)
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        assert!(response.text().await.unwrap().contains("result"));
    }

    /// Fee of a transaction in thousandths of a STRK, and its gas.
    async fn cost(&self, tx: &str) -> (u128, Value) {
        let params = json!({ "transaction_hash": tx });
        let receipt = self.request("starknet_getTransactionReceipt", params).await;
        let fee = receipt["actual_fee"]["amount"].as_str().unwrap();
        let fee = u128::from_str_radix(fee.trim_start_matches("0x"), 16).unwrap();
        (
            fee / 1_000_000_000_000_000,
            receipt["execution_resources"].clone(),
        )
    }
}

fn bytes32(hex_digits: &str) -> [u8; 32] {
    let mut word = [0; 32];
    hex::decode_to_slice(format!("{hex_digits:0>64}"), &mut word).unwrap();
    word
}

fn deploy(url: &str, stellar: [u8; 32], gateway: [u8; 32]) -> Value {
    let groups = Holders::both()[0].groups();
    let names = |group: &Group| group.names.iter().map(hex::encode).collect::<Vec<_>>();
    let rules = json!({
        "stellar": hex::encode(stellar),
        "gateway": hex::encode(gateway),
        "operators": names(&groups.operators),
        "operatorQuorum": groups.operators.quorum,
        "cosigners": names(&groups.cosigners),
        "cosignerQuorum": groups.cosigners.quorum,
        "recovery": names(&groups.recovery),
        "recoveryQuorum": groups.recovery.quorum,
        "quiet": QUIET.to_string(),
        "delay": DELAY.to_string(),
        "minimum": "10000",
        "maximum": "20000000",
        "burst": "20000000",
        "perDay": "100000000",
    });
    let out = Command::new("bun")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/deploy"))
        .args(["-e", DEPLOY, url, KEY, &rules.to_string()])
        .stderr(Stdio::inherit())
        .output()
        .unwrap();
    assert!(out.status.success(), "the vault was not made");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Runs a script with our account. What it says when it fails.
fn script(text: &str, url: &str, last: &str) -> Result<(), String> {
    let done = Command::new("bun")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/deploy"))
        .args(["-e", text, url, KEY, last])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    done.status.success().then_some(()).ok_or(said)
}

async fn apply(courier: &Starknet, call: &Call) -> String {
    let prepared = courier.prepare(call).await.unwrap();
    for _ in 0..50 {
        match courier.send(&prepared).await.unwrap() {
            Fate::Applied => return prepared.tx,
            Fate::Open => tokio::time::sleep(Duration::from_millis(100)).await,
            fate => panic!("{call:?}: {fate:?}"),
        }
    }
    panic!("{call:?} stayed open");
}

#[tokio::test]
#[ignore = "needs starknet-devnet and bun"]
async fn deposits_and_a_release() {
    let devnet = Devnet::start().await;
    let (stellar, gateway) = (
        Sha256::digest("a network").into(),
        Sha256::digest("a gateway").into(),
    );
    let made = deploy(&devnet.url, stellar, gateway);
    let route = Route {
        stellar,
        gateway,
        network: bytes32(made["network"].as_str().unwrap()),
        vault: bytes32(made["vault"].as_str().unwrap()),
        coin: bytes32(STRK).to_vec(),
    };
    let start = made["start"].as_u64().unwrap();
    let courier = Starknet::new(&devnet.url, route.clone(), start, Some(bytes32(KEY))).unwrap();

    assert_eq!(courier.network().await.unwrap(), route.network);
    let [guardians, _] = Holders::both();
    let read = courier.guardians().await.unwrap();
    assert_eq!((read.set, read.groups), (1, guardians.groups()));
    let (funds, enough) = courier.funds().await.unwrap();
    assert!(funds > enough, "{funds}");

    let commit = Sha256::digest("a commit").into();
    let address = courier.show_address(&courier.deposit_address(&commit));
    devnet.mint(&address, 50_000).await;
    assert_eq!(
        courier.waiting(&[commit, word(1)]).await.unwrap(),
        [50_000, 0]
    );

    // The first sweep deploys the contract at the address, the second one flushes it.
    let mut sweeps = Vec::new();
    for (known, units) in [(0, 50_000), (1, 30_000)] {
        if known > 0 {
            devnet.mint(&address, units).await;
        }
        let tx = apply(&courier, &sweep(&courier, &guardians, commit, known).await).await;
        eprintln!("sweep {known}: {:?}", devnet.cost(&tx).await);
        sweeps.push((tx, units));
    }
    assert_eq!(courier.waiting(&[commit]).await.unwrap(), [0]);
    assert_eq!(courier.held().await.unwrap(), 80_000);

    let (deposits, cursor) = courier.deposits(&[(commit, 0)], None).await.unwrap();
    assert_eq!(deposits.len(), 2);
    for (number, (deposit, (tx, units))) in deposits.iter().zip(&sweeps).enumerate() {
        assert_eq!(deposit.id, word(number.try_into().unwrap()));
        assert_eq!((deposit.commit, deposit.units), (commit, *units));
        assert_eq!(&deposit.tx, tx);
        let read = courier.deposit(&deposit.id, tx).await.unwrap();
        assert_eq!(read.as_ref(), Some(deposit));
    }
    assert_eq!(courier.deposit(&word(7), &sweeps[0].0).await.unwrap(), None);
    assert_eq!(courier.deposit(&word(0), "0x123").await.unwrap(), None);
    let (more, _) = courier
        .deposits(&[(commit, 2)], Some(&cursor))
        .await
        .unwrap();
    assert!(more.is_empty());

    let release = Release {
        id: Sha256::digest("a withdrawal").into(),
        recipient: bytes32("0123456789abcdef"),
        units: 70_000,
    };
    let signatures = guardians.sign(&route.release(&release, 1));
    let call = Call::Release {
        release: release.clone(),
        signatures,
    };
    assert!(!courier.released(&release.id).await.unwrap());
    let tx = apply(&courier, &call).await;
    eprintln!("release: {:?}", devnet.cost(&tx).await);
    assert!(courier.released(&release.id).await.unwrap());
    assert_eq!(courier.held().await.unwrap(), 10_000);

    match courier.prepare(&call).await {
        Err(Error::Refused(reason)) => assert!(reason.contains("already released"), "{reason}"),
        other => panic!("a second release: {other:?}"),
    }
    assert!(courier.tip().await.unwrap().0 > start);

    // Coins that were never swept go back to the address that their commit names, and to no other.
    let ours = courier.parse_address(&courier.account()).unwrap();
    for (refund, works) in [(word(5), false), (ours, true)] {
        let (inner, commit) = refundable_by(&courier, &refund);
        let at = courier.show_address(&courier.deposit_address(&commit));
        devnet.mint(&at, 5_000).await;
        let back = courier.refund(&inner, &refund).to_string();
        match (works, script(SEND, &devnet.url, &back)) {
            (true, Ok(())) => {}
            (false, Err(said)) => assert!(said.contains("not yours"), "{said}"),
            (_, other) => panic!("{other:?}"),
        }
        let left = if works { 0 } else { 5_000 };
        assert_eq!(courier.waiting(&[commit]).await.unwrap(), [left]);
    }
    assert_eq!(courier.held().await.unwrap(), 10_000);

    // Without coins for the fee nothing is made that would then count as a failure of the sweep.
    devnet.mint(&address, 40_000).await;
    let sweep = sweep(&courier, &guardians, commit, 2).await;
    courier.prepare(&sweep).await.unwrap();
    script(SPEND, &devnet.url, &format!("0x{STRK}")).unwrap();
    match courier.prepare(&sweep).await {
        Err(Error::Unreachable(reason)) => assert!(reason.contains("our account has"), "{reason}"),
        other => panic!("a transaction nobody pays for: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "needs starknet-devnet and bun"]
async fn guardians_change() {
    let devnet = Devnet::start().await;
    let made = deploy(&devnet.url, [1; 32], [2; 32]);
    let route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: bytes32(made["network"].as_str().unwrap()),
        vault: bytes32(made["vault"].as_str().unwrap()),
        coin: bytes32(STRK).to_vec(),
    };
    let courier = Starknet::new(&devnet.url, route, 0, Some(bytes32(KEY))).unwrap();
    let vault = courier.show_address(&courier.route().vault);
    devnet.mint(&vault, 50_000).await;
    let settle = async |call| {
        apply(&courier, &call).await;
    };
    // A block only comes with a transaction.
    let pass = async || devnet.mint("0x1", 1).await;
    let words = Words {
        expired: "expiry too far",
        not_quiet: "not quiet",
        too_early: "too early",
        again: "already pending",
    };
    hand_on(&courier, settle, pass, word(0xabc), 20_000, words).await;
}
