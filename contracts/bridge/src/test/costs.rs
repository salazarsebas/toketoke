//! What each call takes from the limits of one Stellar transaction. Prints the
//! table for `contracts/README.md`:
//!
//! ```text
//! WASM=<folder with the built contracts> cargo test --release -p bridge costs -- --nocapture
//! ```
//!
//! Without `WASM` it still runs, and the numbers mean nothing.

use super::chain::{Point, Tx};
use super::world::*;
use crate::*;
use soroban_sdk::testutils::Address as _;
use std::println;
use std::vec;
use std::vec::Vec;

const INSTRUCTIONS: i64 = 400_000_000;
const MEMORY: i64 = 41_943_040;
const WRITES: u32 = 200;
const WRITTEN: u32 = 132_096;

/// Reads the meter for the last call and checks it against the network.
fn row(w: &World, what: &str) {
    let r = w.env.cost_estimate().resources();
    let millions = r.instructions / 100_000;
    println!(
        "| {what} | {}.{} | {:.1} | {} | {} |",
        millions / 10,
        millions % 10,
        r.mem_bytes as f64 / 1_048_576.0,
        r.write_entries,
        r.write_bytes
    );
    if std::env::var_os("WASM").is_some() {
        assert!(r.instructions < INSTRUCTIONS, "{what}");
    }
    assert!(
        r.mem_bytes < MEMORY && r.write_entries <= WRITES && r.write_bytes <= WRITTEN,
        "{what}"
    );
}

/// Deposits of one user, old enough to be spent.
fn deposits(w: &mut World, user: &Address, n: usize, sats: i64) -> Vec<Point> {
    let txs: Vec<Tx> = (0..n).map(|_| w.deposit(user, sats)).collect();
    w.mine(&txs);
    w.mine_empty(FINAL - 1);
    for tx in &txs {
        w.try_credit(w.version, user, tx).unwrap().unwrap();
    }
    txs.iter().map(|t| (t.id(), 1)).collect()
}

/// The largest transaction nodes relay, with one output to `script` at the end.
fn large(inputs: Vec<Point>, script: Vec<u8>) -> Tx {
    let filler = vec![0x6a; 200];
    let mut outputs = vec![(0, filler); 252];
    outputs[251] = (3_000_000, script);
    Tx::new(inputs, outputs)
}

#[test]
fn every_call_fits_into_a_transaction() {
    let mut w = World::new();
    println!("| Call | Instructions, millions | Memory, MB | Entries written | Bytes written |");
    println!("| --- | --- | --- | --- | --- |");
    w.mine_empty(1);
    row(&w, "`bitcoin_client.submit`, one header without signature");

    let (user, first) = w.funded(2_000_000);
    row(&w, "`bridge.credit`");
    let capital = w.capital(&[3_000_000, 3_000_000, 3_000_000]);
    row(&w, "`bridge.list`, three coins");
    let (id, _) = w.request(&user, 20_000);
    row(&w, "`bridge.request`");
    w.bridge.cancel(&id, &user);
    row(&w, "`bridge.cancel`");
    let (id, _) = w.request(&user, 20_000);
    let small = w.try_approve(&[first], &[id]).unwrap().unwrap();
    row(&w, "`bridge.approve`, one deposit and one payee");
    let small = w.recorded(&small);
    w.bury(&small);
    w.try_settle(&small).unwrap().unwrap();
    row(&w, "`bridge.settle`");

    let many = deposits(&mut w, &user, 33, 1_000_000);
    let (id, _) = w.request(&user, 3_230_000);
    let wide = w.try_approve(&many, &[id]).unwrap().unwrap();
    row(&w, "`bridge.approve`, 33 deposits and one payee");
    let wide = w.recorded(&wide);
    w.finish(&wide);
    let coin = w.capital(&[90_000_000])[0];
    let _ = w.funded(90_000_000);
    let owner = w.funded(80_000_000).0;
    let ids: Vec<_> = (0..190).map(|_| w.request(&owner, 2_000).0).collect();
    let most = (1..=190)
        .rev()
        .find(|n| w.try_approve(&[coin], &ids[..*n]).is_ok())
        .unwrap();
    row(
        &w,
        &std::format!("`bridge.approve`, one coin and {most} payees"),
    );

    let many = deposits(&mut w, &user, 34, 100_000);
    w.bridge.relocate(&w.points(&many), &1);
    row(&w, "`bridge.relocate`, 34 deposits");
    let tx = w.deposit(&user, 1_000_000);
    w.bury(&tx);
    w.try_refuse(0, &user, &tx).unwrap().unwrap();
    row(&w, "`bridge.refuse`");

    let vault = w.vault();
    let input = w.fresh_coin();
    let gift = large(vec![input], vault.clone());
    w.bury(&gift);
    w.bridge.list(
        &w.b(&gift.raw()),
        &soroban_sdk::vec![&w.env, 251],
        &0,
        &w.proof(&gift.id()),
    );
    row(&w, "`bridge.list` from a transaction of 53 kB");
    let theft = large(vec![capital[0]], vault);
    w.bury(&theft);
    w.try_report(&theft, 0).unwrap().unwrap();
    row(&w, "`bridge.report` of a transaction of 53 kB");
    w.rotate();
    row(&w, "`bridge.rotate`");
    w.bridge.pay_fees();
    row(&w, "`bridge.pay_fees`");
    let watcher = w.bridge.config().watchers.get(9).unwrap();
    w.bridge.stop_payouts(&watcher);
    row(&w, "`bridge.stop_payouts`");
    w.bridge.stop_credits(&watcher);
    row(&w, "`bridge.stop_credits`");
    w.bridge.resume_payouts();
    row(&w, "`bridge.resume_payouts`");
    w.bridge.resume_credits();
    row(&w, "`bridge.resume_credits`");

    let user = w.user();
    let tx = w.deposit(&user, 1_000_000);
    w.mine(std::slice::from_ref(&tx));
    w.mine_empty(1);
    w.try_credit(w.version, &user, &tx).unwrap().unwrap();
    w.reorg(2, |_| vec![]);
    w.bridge.discount(&w.point(&(tx.id(), 1)));
    row(&w, "`bridge.discount`");
    w.bury(&tx);
    w.bridge.restore(&w.b(&tx.raw()), &1, &w.proof(&tx.id()));
    row(&w, "`bridge.restore`");
}

#[test]
fn signet_headers_fit_in_batches() {
    let v: serde_json::Value =
        serde_json::from_str(include_str!("../../../bitcoin-client/fixtures/signet.json")).unwrap();
    let w = World::new();
    let raw = |v: &serde_json::Value| w.b(&hex::decode(v.as_str().unwrap()).unwrap());
    let number = |v: &serde_json::Value| u32::try_from(v.as_u64().unwrap()).unwrap();
    let params = bitcoin_client::Params {
        pow_limit_bits: 0x1e03_77ae,
        retarget: true,
        challenge: w.b(&toketoke_bitcoin::signet::DEFAULT_CHALLENGE),
    };
    let period = bitcoin_client::Period {
        bits: number(&v["period"]["bits"]),
        first_time: number(&v["period"]["first_time"]),
    };
    let start = number(&v["checkpoint_start"]);
    let blocks = v["blocks"].as_array().unwrap();
    // Which of two keys signed is found by trying.
    for n in [1, 3] {
        let at = Address::generate(&w.env);
        let args = (params.clone(), start, raw(&v["checkpoint"]), period.clone());
        deploy(
            &w.env,
            &at,
            "bitcoin_client",
            bitcoin_client::BitcoinClient,
            args,
        );
        let c = bitcoin_client::BitcoinClientClient::new(&w.env, &at);
        let mut headers = w.b(&[]);
        blocks[..n]
            .iter()
            .for_each(|b| headers.append(&raw(&b["header"])));
        let accepted = (0..1u32 << n).any(|ids| {
            let sigs = blocks[..n]
                .iter()
                .enumerate()
                .map(|(i, b)| bitcoin_client::BlockSig {
                    coinbase: raw(&b["coinbase"]),
                    siblings: raw(&b["siblings"]),
                    recovery_id: ids >> i & 1,
                });
            let sigs = soroban_sdk::Vec::from_iter(&w.env, sigs);
            c.try_submit(&(start + 10), &headers, &sigs).is_ok()
        });
        assert!(accepted);
        row(
            &w,
            &std::format!("`bitcoin_client.submit`, {n} signet headers"),
        );
    }
}
