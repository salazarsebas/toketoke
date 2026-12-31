//! Writes down what the contracts compute, for everybody who computes it again:
//! `crates/bitcoin/vectors/*.json`. Fails if the files say something else.
//! `UPDATE_VECTORS=1` writes them.

use super::chain::{Point, once};
use super::world::*;
use crate::*;
use bech32::Fe32;
use bech32::hrp::{BCRT, Hrp, TB};
use serde_json::{Value, json};
use soroban_sdk::address_payload::AddressPayload;
use soroban_sdk::testutils::Ledger;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

/// Public keys of the secrets 1 to 13. They must never hold value.
const KEYS: [&str; 13] = [
    "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
    "02c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5",
    "02f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9",
    "02e493dbf1c10d80f3581e4904930b1404cc6c13900ee0758474fa94abe8c4cd13",
    "022f8bde4d1a07209355b4a7250a5c5128e88b84bddc619ab7cba8d569b240efe4",
    "03fff97bd5755eeea420453a14355235d382f6472f8568a18b2f057a1460297556",
    "025cbdf0646e5db4eaa398f365f2ea7a0e3d419b7e0330e39ce92bddedcac4f9bc",
    "022f01e5e15cca351daff3843fb70f3c2f0a1bdd05e5af888a67784ef3e10a2a01",
    "03acd484e2f0c7f65309ad178a9f559abde09796974c57e714c35f110dfc27ccbe",
    "03a0434d9e47f3c86235477c7b1ae6ae5d3442d49b1943c2b752a68e2a47e247c7",
    "03774ae7f858a9411e5ef4246b70c65aac5649980be5c17891bbec17895da008cb",
    "03d01115d548e7561b15c38f004d734633687cf4419620095bc5b0f47070afe85a",
    "03f28773c2d975288bc7d1d205c3748651b075fbc6610e58cddeeddf8f19405aa8",
];
/// Key hash of the secret 14.
const REFUND_HASH: &str = "726d44b7af8228257c030bafe764d3c5839d5c02";
const STELLAR_TESTNET: &str = "Test SDF Network ; September 2015";
/// Genesis block hashes the way explorers show them.
const SIGNET: &str = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";
const REGTEST: &str = "0f9188f13cb7b2c71f2a335e3a4fc328bf5beb436012afca590b1a11466e2206";

fn unhex<const N: usize>(s: &str) -> [u8; N] {
    hex::decode(s).unwrap().try_into().unwrap()
}

/// Between the order in which hashes are computed and the one in which they are
/// shown.
fn turned(mut id: [u8; 32]) -> [u8; 32] {
    id.reverse();
    id
}

fn address(network: Hrp, spk: &[u8]) -> String {
    let version = Fe32::try_from(if spk[0] == 0 { 0 } else { spk[0] - 0x50 }).unwrap();
    bech32::segwit::encode(network, version, &spk[2..]).unwrap()
}

fn contract(env: &Env, tag: u8) -> Address {
    AddressPayload::ContractIdHash(BytesN::from_array(env, &[tag; 32])).to_address(env)
}

/// The settings of the testnet release.
fn world(genesis: &str) -> World {
    let network = turned(unhex(genesis));
    World::with(|env, s| {
        env.ledger()
            .set_network_id(once(STELLAR_TESTNET.as_bytes()));
        let group = |keys: &[&str]| Bytes::from_slice(env, &hex::decode(keys.concat()).unwrap());
        s.bridge = contract(env, 0xb1);
        s.keys = Keys {
            quorum: 5,
            operators: group(&KEYS[..7]),
            cosign: 2,
            cosigners: group(&KEYS[7..10]),
            recover: 2,
            recovery: group(&KEYS[10..]),
        };
        let c = &mut s.config;
        c.registry = contract(env, 0xa1);
        c.bitcoin_network = BytesN::from_array(env, &network);
        (c.min_confirmations, c.final_confirmations, c.fresh) = (3, 3, 1_008);
        (c.refund_after, c.recover_after) = (4_320, 26_280);
        (c.min_amount, c.min_coin, c.fee_min) = (5_000, 5_000, 50);
    })
}

fn deposit(w: &World, name: &str, salt: u32, to: &Address, net: Hrp) -> (Terms, Vec<u8>, Value) {
    let refund = BytesN::from_array(&w.env, &unhex(REFUND_HASH));
    let terms = Terms {
        version: 0,
        to: to.clone(),
        salt,
        refund,
    };
    let (script, spk) = w.bridge.deposit_address(&terms);
    let spk = spk.to_array().to_vec();
    let v = json!({
        "name": name,
        "terms": { "version": 0, "to": to.to_string().to_string(), "salt": salt, "refund": REFUND_HASH },
        "witness_script": hex::encode(script.iter().collect::<Vec<u8>>()),
        "script_pubkey": hex::encode(&spk),
        "address": address(net, &spk),
    });
    (terms, spk, v)
}

fn payout(w: &World, name: &str, txid: &BytesN<32>) -> Value {
    let order = w.bridge.order(txid).unwrap();
    let tx = w.recorded(txid);
    let inputs = tx.inputs.iter().map(|o: &Point| {
        let c = w.bridge.coin(&w.point(o)).unwrap();
        let kind = if c.deposit { "deposit" } else { "vault" };
        json!({ "txid": hex::encode(turned(o.0)), "vout": o.1, "sats": c.sats, "held_by": kind })
    });
    let outputs = tx
        .outputs
        .iter()
        .map(|(sats, script)| json!({ "sats": sats, "script_pubkey": hex::encode(script) }));
    json!({
        "name": name,
        "inputs": inputs.collect::<Vec<_>>(),
        "payees": order.payees,
        "vault_outputs": order.parts,
        "outputs": outputs.collect::<Vec<_>>(),
        "raw": hex::encode(order.raw.iter().collect::<Vec<u8>>()),
        "txid": hex::encode(turned(tx.id())),
    })
}

fn vectors(network: &str, genesis: &str, hrp: Hrp) -> Value {
    let mut w = world(genesis);
    let user = contract(&w.env, 0xc1);
    w.env.register_at(&user, Wallet, ());
    let account =
        AddressPayload::AccountIdPublicKeyEd25519(BytesN::from_array(&w.env, &[0xd1; 32]));
    let (_, _, to_account) = deposit(&w, "to an account", 0, &account.to_address(&w.env), hrp);
    let (terms, spk, mut to_contract) = deposit(&w, "to a contract", 7, &user, hrp);

    // Two deposits to one address, credited on what guardians signed.
    let mut coins = vec![];
    for sats in [12_345_678, 20_000_001] {
        let input = w.fresh_coin();
        let tx = super::chain::Tx::new(vec![input], vec![(777, thief()), (sats, spk.clone())]);
        w.bury(&tx);
        if coins.is_empty() {
            let seen = w.seen(&user, &tx);
            let digest = w.registry.digest(&seen).to_array();
            let signed = [&b"Stellar Signed Message:\n"[..], &digest].concat();
            to_contract["attestation"] = json!({
                "txid": hex::encode(turned(tx.id())),
                "vout": 1,
                "sats": sats,
                "registry": w.registry.address.to_string().to_string(),
                "source_network": hex::encode(seen.source.network.to_array()),
                "source_emitter": hex::encode(seen.source.emitter.to_array()),
                "source_id": hex::encode(seen.source.id.to_array()),
                "asset": hex::encode(seen.asset.to_array()),
                "guardian_set": seen.guardian_set,
                "expiry": seen.expiry,
                "digest": hex::encode(digest),
                "ed25519_message": hex::encode(once(&signed)),
            });
        }
        w.credit_terms(&terms, &tx).unwrap().unwrap();
        coins.push((tx.id(), 1));
    }
    let capital = w.capital(&[3_000_000, 2_000_000, 1_998_000]);

    let form = |head: &[u8], n: usize, tail: &[u8]| [head, &[7; 32][..n], tail].concat();
    let ask = |w: &World, salt: u8, units: i64, script: &[u8]| {
        w.bridge.request(
            &user,
            &BytesN::from_array(&w.env, &[salt; 32]),
            &units,
            &w.b(script),
        )
    };
    let mut payouts = vec![];

    let id = ask(&w, 1, 200_000, &form(&[0, 0x14], 20, &[]));
    let txid = w.try_approve(&coins[..1], &[id]).unwrap().unwrap();
    payouts.push(payout(&w, "one payee from a deposit, with change", &txid));

    let ids = [
        ask(&w, 2, 100_000, &form(&[0x51, 0x20], 32, &[])),
        ask(&w, 3, 150_000, &form(&[0xa9, 0x14], 20, &[0x87])),
        ask(
            &w,
            4,
            160_000,
            &form(&[0x76, 0xa9, 0x14], 20, &[0x88, 0xac]),
        ),
        ask(&w, 5, 20_000, &form(&[0, 0x20], 32, &[])),
    ];
    let txid = w.try_approve(&capital[..2], &ids).unwrap().unwrap();
    payouts.push(payout(
        &w,
        "every script form, from two coins of the vault",
        &txid,
    ));

    let id = ask(&w, 6, 200_000, &form(&[0, 0x14], 20, &[]));
    let txid = w.try_approve(&capital[2..], &[id]).unwrap().unwrap();
    payouts.push(payout(&w, "exact, without change", &txid));

    let txid = w.bridge.relocate(&w.points(&coins[1..]), &2);
    payouts.push(payout(
        &w,
        "a deposit moved into the vault, in two parts",
        &txid,
    ));

    let small = w.fresh_coin();
    let small = super::chain::Tx::new(vec![small], vec![(777, thief()), (4_000, spk)]);
    w.bury(&small);
    let proof = w.proof(&small.id());
    let txid = w.bridge.refuse(&terms, &w.b(&small.raw()), &1, &proof);
    payouts.push(payout(&w, "a refused deposit goes back", &txid));

    let vault = w.vault();
    let vault_script = w.inside(|b| {
        let script = b.vault_script(&b.vault(0).keys);
        script.as_slice().to_vec()
    });
    json!({
        "about": "Computed by the contracts. Keys are those of the secrets 1 to 13 and must never hold value. \
            txid is in the order explorers show, everything else in the order it is hashed or serialized.",
        "network": network,
        "stellar_network": STELLAR_TESTNET,
        "bridge": w.bridge.address.to_string().to_string(),
        "refund_after": 4_320,
        "recover_after": 26_280,
        "operators": KEYS[..7],
        "cosigners": KEYS[7..10],
        "recovery": KEYS[10..],
        "vault": {
            "witness_script": hex::encode(vault_script),
            "script_pubkey": hex::encode(&vault),
            "address": address(hrp, &vault),
        },
        "deposits": [to_account, to_contract],
        "payouts": payouts,
    })
}

fn thief() -> Vec<u8> {
    vec![0, 0x14, 9]
}

#[test]
fn the_published_vectors_are_what_the_contracts_compute() {
    for (name, genesis, hrp) in [("signet", SIGNET, TB), ("regtest", REGTEST, BCRT)] {
        let path = format!(
            "{}/../../crates/bitcoin/vectors/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let now = vectors(name, genesis, hrp);
        if std::env::var_os("UPDATE_VECTORS").is_some() {
            std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
        }
        let published: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(published, now, "{name}");
    }
}
