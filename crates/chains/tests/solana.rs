//! The vault on a validator of our own, which the test starts. `vaults/solana/test.sh` builds the program and runs it.

#![allow(clippy::unwrap_used)]

use std::{
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use bitcoin::secp256k1::SecretKey;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toketoke_chains::{
    solana::Solana,
    vault::{Call, Courier, Error, Fate, Prepared, Release, Route, Vault, sign},
};
use tokio::time::sleep;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Our account, which pays. A key for this test only.
const KEY: [u8; 32] = [11; 32];
const SOL: u64 = 1_000_000_000;

struct Validator {
    child: Child,
    ledger: PathBuf,
    url: String,
}

impl Drop for Validator {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.ledger);
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn file(path: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{path}")).unwrap()
}

/// The one that gets deployed, or the one that test.sh has just built.
fn built() -> String {
    std::env::var("VAULT_SO").unwrap_or_else(|_| format!("{ROOT}/vaults/solana/vault.so"))
}

async fn start() -> Validator {
    let program = file("vaults/solana/program-id.txt");
    let ledger = std::env::temp_dir().join(format!("toketoke-solana-{}", std::process::id()));
    // The websocket takes the port after the one for requests, so both come from below the ones handed out.
    let rpc = 20_000 + u16::try_from(std::process::id() % 5_000).unwrap() * 2;
    let dynamic = 31_000 + u16::try_from(std::process::id() % 1_000).unwrap() * 30;
    let child = Command::new("solana-test-validator")
        .args(["--quiet", "--reset", "--bind-address", "127.0.0.1"])
        .args(["--ledger", ledger.to_str().unwrap()])
        .args(["--rpc-port", &rpc.to_string()])
        .args(["--faucet-port", &free_port().to_string()])
        .args(["--gossip-port", &free_port().to_string()])
        .args([
            "--dynamic-port-range",
            &format!("{dynamic}-{}", dynamic + 29),
        ])
        .args(["--bpf-program", program.trim(), &built()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let validator = Validator {
        child,
        ledger,
        url: format!("http://127.0.0.1:{rpc}"),
    };
    let until = Instant::now() + Duration::from_secs(60);
    while try_call(
        &validator.url,
        "getSlot",
        json!([{ "commitment": "finalized" }]),
    )
    .await
    .is_none_or(|slot| slot.as_u64() == Some(0))
    {
        assert!(Instant::now() < until, "the validator did not start");
        sleep(Duration::from_millis(500)).await;
    }
    validator
}

async fn try_call(url: &str, method: &str, params: Value) -> Option<Value> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let response = reqwest::Client::new()
        .post(url)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .ok()?;
    let answer: Value = serde_json::from_str(&response.text().await.ok()?).ok()?;
    answer.get("result").cloned()
}

async fn call(url: &str, method: &str, params: Value) -> Value {
    try_call(url, method, params).await.expect(method)
}

async fn finalized(url: &str, signature: &str) {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let params = json!([[signature], { "searchTransactionHistory": true }]);
        let status = call(url, "getSignatureStatuses", params).await["value"][0].clone();
        if status["confirmationStatus"] == "finalized" {
            assert!(status["err"].is_null(), "{status}");
            return;
        }
        assert!(Instant::now() < until, "not finalized: {signature}");
        sleep(Duration::from_millis(500)).await;
    }
}

async fn airdrop(url: &str, to: &[u8; 32], lamports: u64) {
    let to = bs58::encode(to).into_string();
    let signature = call(url, "requestAirdrop", json!([to, lamports])).await;
    finalized(url, signature.as_str().unwrap()).await;
}

async fn balance(url: &str, of: &[u8; 32]) -> u64 {
    let params = json!([bs58::encode(of).into_string(), { "commitment": "finalized" }]);
    call(url, "getBalance", params).await["value"]
        .as_u64()
        .unwrap()
}

fn vectors() -> Value {
    serde_json::from_str(&file("crates/chains/vectors/vault.json")).unwrap()
}

fn bytes<const N: usize>(value: &Value) -> [u8; N] {
    hex::decode(value.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

/// Settings as the program takes them, with the test guardians.
fn settings(network: [u8; 32], stellar: [u8; 32], gateway: [u8; 32]) -> Vec<u8> {
    let mut settings = [network, stellar, gateway].concat();
    // Minimum, maximum, burst and per day, in units of which a SOL has ten million.
    for n in [10_000_u64, 20_000_000, 30_000_000, 100_000_000] {
        settings.extend(n.to_le_bytes());
    }
    settings.extend([5, 2, 7, 3]);
    for group in ["operators", "cosigners"] {
        for guardian in vectors()[group].as_array().unwrap() {
            settings.extend(bytes::<20>(&guardian["address"]));
        }
    }
    settings
}

/// Puts the program on the cluster the way the README says. The validator takes any format for the program it starts
/// with, and a public cluster refuses the old ones.
fn deploy(validator: &Validator) {
    let payer = validator.ledger.join("payer.json");
    let key = SigningKey::from_bytes(&KEY).to_keypair_bytes();
    std::fs::write(&payer, json!(key.to_vec()).to_string()).unwrap();
    let done = Command::new("solana")
        .args(["program", "deploy", "--final", "--url", &validator.url])
        .args(["--keypair", payer.to_str().unwrap(), &built()])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{error}");
}

/// Sends `Create` and gives the address of the vault, which the `solana` tool derives.
async fn create(url: &str, program: &[u8; 32], settings: &[u8]) -> [u8; 32] {
    let derived = Command::new("solana")
        .args([
            "find-program-derived-address",
            &bs58::encode(program).into_string(),
        ])
        .args([
            "string:vault",
            &format!("hex:{}", hex::encode(Sha256::digest(settings))),
        ])
        .output()
        .unwrap();
    let mut vault = [0; 32];
    let derived = String::from_utf8(derived.stdout).unwrap();
    bs58::decode(derived.trim()).onto(&mut vault).unwrap();

    let key = SigningKey::from_bytes(&KEY);
    let latest = call(url, "getLatestBlockhash", json!([])).await;
    let mut blockhash = [0; 32];
    bs58::decode(latest["value"]["blockhash"].as_str().unwrap())
        .onto(&mut blockhash)
        .unwrap();
    let length = settings.len() + 1;
    let mut message = vec![1, 0, 2, 4];
    for account in [
        &key.verifying_key().to_bytes(),
        &vault,
        &[0; 32],
        program,
        &blockhash,
    ] {
        message.extend(account);
    }
    message.extend([1, 3, 3, 0, 1, 2]);
    message.extend([
        u8::try_from(length % 128 + 128).unwrap(),
        u8::try_from(length / 128).unwrap(),
        0,
    ]);
    message.extend(settings);
    let signature = key.sign(&message).to_bytes();
    let transaction = [&[1][..], &signature, &message].concat();
    let params = json!([STANDARD.encode(transaction), { "encoding": "base64" }]);
    let sent = call(url, "sendTransaction", params).await;
    finalized(url, sent.as_str().unwrap()).await;
    vault
}

/// Sends until the transaction is final, as the server does.
async fn settle(courier: &Solana, call: &Call) -> Prepared {
    let prepared = courier.prepare(call).await.unwrap();
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        match courier.send(&prepared).await.unwrap() {
            Fate::Applied => return prepared,
            Fate::Open => assert!(Instant::now() < until, "still open"),
            other => panic!("{other:?}"),
        }
        sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs solana-test-validator and the built program"]
async fn a_deposit_and_a_release() {
    let validator = start().await;
    let url = &validator.url;
    let mut program = [0; 32];
    bs58::decode(file("vaults/solana/program-id.txt").trim())
        .onto(&mut program)
        .unwrap();

    let genesis = call(url, "getGenesisHash", json!([])).await;
    let mut network = [0; 32];
    bs58::decode(genesis.as_str().unwrap())
        .onto(&mut network)
        .unwrap();
    let case = vectors()["cases"][1].clone();
    assert_eq!(case["name"], "solana");
    let stellar = bytes(&case["stellar_network"]);
    let gateway = bytes(&case["gateway"]);
    let payer = SigningKey::from_bytes(&KEY).verifying_key().to_bytes();
    airdrop(url, &payer, 10 * SOL).await;
    deploy(&validator);
    let vault = create(url, &program, &settings(network, stellar, gateway)).await;
    let route = Route {
        stellar,
        gateway,
        network,
        vault,
        coin: Vec::new(),
    };
    let courier = Solana::new(url, route.clone(), 0, Some(KEY)).unwrap();

    assert_eq!(courier.network().await.unwrap(), network);
    let guardians = courier.guardians().await.unwrap();
    assert_eq!(
        (guardians.operators.len(), guardians.operator_quorum),
        (7, 5)
    );
    assert_eq!(
        (guardians.cosigners.len(), guardians.cosigner_quorum),
        (3, 2)
    );
    assert_eq!(courier.held().await.unwrap(), 0);
    assert!(courier.tip().await.unwrap().0 > 0);

    let commit = [3; 32];
    let address = courier.deposit_address(&commit);
    airdrop(url, &address, SOL / 20).await;
    assert_eq!(courier.waiting(&[commit]).await.unwrap(), [500_000]);
    let sweep = settle(&courier, &Call::Sweep { commit, known: 0 }).await;
    let (found, _) = courier.deposits(&[(commit, 0)], None).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].units, &found[0].tx), (500_000, &sweep.tx));
    let read = courier.deposit(&found[0].id, &sweep.tx).await.unwrap();
    assert_eq!(read.as_ref(), Some(&found[0]));
    assert_eq!(courier.waiting(&[commit]).await.unwrap(), [0]);
    assert_eq!(courier.held().await.unwrap(), 500_000);

    // A caller that has seen nothing gets the next number.
    airdrop(url, &address, SOL / 100).await;
    settle(&courier, &Call::Sweep { commit, known: 0 }).await;
    let (found, _) = courier.deposits(&[(commit, 0)], None).await.unwrap();
    let units: Vec<_> = found.iter().map(|d| d.units).collect();
    assert_eq!(units, [500_000, 100_000]);

    let recipient = [9; 32];
    // Nobody yet, then our own wallet. The rest the runtime keeps for itself.
    assert!(courier.accepts(&recipient).await.unwrap());
    assert!(courier.accepts(&payer).await.unwrap());
    let clock = courier.parse_address("SysvarC1ock11111111111111111111111111111111");
    for closed in [[0; 32], clock.unwrap(), program] {
        assert!(!courier.accepts(&closed).await.unwrap(), "{closed:?}");
    }
    let release = Release {
        id: [5; 32],
        recipient,
        units: 200_000,
    };
    let digest = route.release(&release).digest();
    let signatures = ["operators", "cosigners"]
        .iter()
        .flat_map(|group| vectors()[group].as_array().unwrap().clone())
        .map(|g| {
            sign(
                &SecretKey::from_slice(&bytes::<32>(&g["key"])).unwrap(),
                &digest,
            )
        })
        .collect();
    let pay = Call::Release {
        release: release.clone(),
        signatures,
    };
    assert!(!courier.released(&release.id).await.unwrap());
    settle(&courier, &pay).await;
    assert!(courier.released(&release.id).await.unwrap());
    assert_eq!(balance(url, &recipient).await, 20_000_000);
    assert_eq!(courier.held().await.unwrap(), 400_000);
    assert_eq!(
        courier.prepare(&pay).await,
        Err(Error::Refused("done before".into()))
    );

    // Never sent, and its blockhash counted as expired.
    airdrop(url, &address, SOL / 100).await;
    let mut unsent = courier
        .prepare(&Call::Sweep { commit, known: 2 })
        .await
        .unwrap();
    unsent.envelope[..8].fill(0);
    assert_eq!(courier.send(&unsent).await, Ok(Fate::Dead));
}
