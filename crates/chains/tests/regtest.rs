//! Spends from a vault and a deposit on a node of our own, the way the server does it. Needs a regtest node with
//! `-txindex=1` at `REGTEST_URL` (`http://user:password@127.0.0.1:port`).
//! Run with `cargo test -p toketoke-chains --test regtest -- --ignored`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use serde_json::json;
use toketoke_bitcoin::{
    hash::Native,
    header::Header,
    merkle::root_from_half_hashed,
    payout as writer,
    script::{self, Group, Locks},
};
use toketoke_chains::btc::{
    Chain, Core,
    bitcoin::{
        Address, KnownHrp, Network, OutPoint, ScriptBuf, Transaction, Txid, consensus,
        hashes::Hash, secp256k1::SecretKey,
    },
    payout::{self, FeeCoin, Spend},
    proof,
};

fn secret(n: u8) -> SecretKey {
    SecretKey::from_slice(&[n; 32]).unwrap()
}

fn group(range: std::ops::Range<u8>) -> Vec<u8> {
    range.flat_map(|n| payout::public_key(&secret(n))).collect()
}

#[tokio::test]
#[ignore = "needs a regtest node"]
async fn a_payout_without_fee_is_mined_with_its_child() {
    let url = std::env::var("REGTEST_URL").expect("REGTEST_URL");
    let node = Core::new(&url);
    let run = std::process::id();
    let (miner_name, watch_name) = (format!("miner{run}"), format!("watch{run}"));
    node.call("createwallet", json!([miner_name]))
        .await
        .unwrap();
    node.call("createwallet", json!([watch_name, true, true]))
        .await
        .unwrap();
    let miner = Core::new(&format!("{url}/wallet/{miner_name}"));
    let watch = Core::new(&format!("{url}/wallet/{watch_name}"));
    let home = miner.call("getnewaddress", json!([])).await.unwrap();
    miner
        .call("generatetoaddress", json!([101, home]))
        .await
        .unwrap();

    let (operators, cosigners, recovery) = (group(1..8), group(11..14), group(21..24));
    let locks = Locks {
        operators: Group {
            need: 5,
            keys: &operators,
        },
        cosigners: Group {
            need: 2,
            keys: &cosigners,
        },
    };
    let vault = script::vault_script(
        &locks,
        &Group {
            need: 2,
            keys: &recovery,
        },
        26_280,
    );
    let deposit = script::deposit_script(&locks, &[7; 32], &[9; 20], 4_320);
    let scripts = [vault, deposit].map(|s| ScriptBuf::from_bytes(s.as_slice().to_vec()));

    let fee_key = secret(40);
    let mut coins = Vec::new();
    let fee_script = payout::fee_wallet_script(&fee_key);
    for (script, btc) in [
        (scripts[0].to_p2wsh(), 1.0),
        (scripts[1].to_p2wsh(), 0.5),
        (fee_script.clone(), 0.01),
    ] {
        let address = Address::from_script(&script, Network::Regtest).unwrap();
        let txid = miner
            .call("sendtoaddress", json!([address.to_string(), btc]))
            .await
            .unwrap();
        let txid: Txid = txid.as_str().unwrap().parse().unwrap();
        miner
            .call("generatetoaddress", json!([1, home]))
            .await
            .unwrap();
        let found = watch.history(&script).await.unwrap();
        let received = found
            .iter()
            .find(|r| r.outpoint.txid == txid)
            .expect("seen by the watching wallet");
        coins.push(*received);
    }
    let address = payout::fee_wallet_address(&fee_key, KnownHrp::Regtest);
    assert_eq!(address.script_pubkey(), fee_script);

    // As the bridge writes it: both coins, one payee, the rest to the vault, an anchor, no fee.
    let point = |at: &OutPoint| {
        let mut bytes = at.txid.to_byte_array().to_vec();
        bytes.extend_from_slice(&at.vout.to_le_bytes());
        bytes
    };
    let inputs = [point(&coins[0].outpoint), point(&coins[1].outpoint)].concat();
    let mut payees = writer::Outputs::new();
    writer::put_output(&mut payees, 30_000_000, &fee_script.to_bytes());
    let vault_spk: [u8; 34] = scripts[0].to_p2wsh().to_bytes().try_into().unwrap();
    let raw = writer::write(&inputs, payees.as_slice(), 1, &vault_spk, 120_000_000, 1);
    let unsigned: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let spends: Vec<Spend> = scripts
        .iter()
        .zip(&coins)
        .map(|(s, c)| Spend {
            witness_script: s.clone(),
            sats: c.sats,
        })
        .collect();

    let signatures: BTreeMap<_, _> = (1..6)
        .chain(11..13)
        .map(|n| {
            (
                payout::public_key(&secret(n)),
                payout::sign(&unsigned, &spends, &secret(n)).unwrap(),
            )
        })
        .collect();
    let parent = payout::finish(&unsigned, &spends, &signatures).unwrap();
    let fee_coin = FeeCoin {
        outpoint: coins[2].outpoint,
        sats: coins[2].sats,
    };
    let child = payout::pay_for_parent(&parent, &[fee_coin], &fee_key, 3).unwrap();
    node.broadcast_package(
        &consensus::serialize(&parent),
        &consensus::serialize(&child),
    )
    .await
    .unwrap();

    let txid = parent.compute_txid();
    assert_eq!(node.tx_height(&txid).await.unwrap(), Some(None));
    // Spent, but only by a transaction that waits.
    let coin = coins[0].outpoint;
    assert!(!node.is_unspent(&coin).await.unwrap());
    assert!(!node.is_spent_in_block(&coin).await.unwrap());
    miner
        .call("generatetoaddress", json!([1, home]))
        .await
        .unwrap();
    assert!(node.is_spent_in_block(&coin).await.unwrap());
    let unknown = OutPoint::new(Txid::from_byte_array([7; 32]), 0);
    assert!(!node.is_spent_in_block(&unknown).await.unwrap());
    let kept = OutPoint {
        txid: parent.compute_txid(),
        vout: 1,
    };
    assert!(!node.is_spent_in_block(&kept).await.unwrap());

    let found = proof::inclusion(&node, &txid)
        .await
        .unwrap()
        .expect("mined");
    let root = root_from_half_hashed(&Native, &txid.to_byte_array(), found.index, &found.siblings);
    assert_eq!(root, Some(Header(&found.header).merkle_root()));
    let tip = node.tip().await.unwrap();
    let batch = proof::headers(&node, tip.height - 2, 10, None)
        .await
        .unwrap();
    assert_eq!(batch.headers.len(), 160);
}
