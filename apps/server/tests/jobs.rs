//! A whole deposit and a whole withdrawal, with the process killed at every call to the chains in turn, and with
//! two workers at once. Nothing may be credited, approved, paid or settled twice.

mod common;

use std::sync::Arc;

use common::{Test, start};
use serde_json::{Value, json};
use toketoke_server::chain::fake::{GUARDIAN, Order, attestation_of};
use toketoke_server::chain::{Event, Stage};
use toketoke_server::work;

const PASSES: [&str; 8] = [
    "scan",
    "snapshot",
    "watch",
    "events",
    "credit",
    "sent",
    "withdrawals",
    "payouts",
];

/// One pass. True if it was killed.
async fn pass(t: &Test, kind: &'static str) -> bool {
    let app = t.app.clone();
    tokio::spawn(async move { work::run(&app, kind).await.map_err(|e| e.to_string()) })
        .await
        .is_err()
}

/// What guardians and miners do between the passes.
async fn outside(t: &Test) {
    let (_, work) = t.get("/relay/v1/work").await;
    for d in work["deposits"].as_array().into_iter().flatten() {
        let mut txid: [u8; 32] = hex::decode(d["txid"].as_str().expect("a txid"))
            .expect("hex")
            .try_into()
            .expect("32");
        txid.reverse();
        let body = json!({
            "txid": d["txid"], "vout": d["vout"], "guardian_set": 1,
            "expiry": common::expiry(2),
            "key": hex::encode(GUARDIAN), "signature": hex::encode(attestation_of(&GUARDIAN, &txid)),
        });
        t.request("POST", "/relay/v1/attestations", Some(body), None)
            .await;
    }
    for order in work["orders"].as_array().into_iter().flatten() {
        let body = json!({ "order": order, "key": "02", "signatures": [hex::encode(b"signed")] });
        t.request("POST", "/relay/v1/signatures", Some(body), None)
            .await;
    }
    t.chains.mine(1);
}

async fn prepare(t: &Test) -> (String, String) {
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let address = deposit["next_action"]["deposit_address"]["address"]
        .as_str()
        .expect("an address");
    t.chains.pay(address, 150_000);
    let withdrawal = t.withdrawal("out").await;
    let id = withdrawal["id"].as_str().expect("an id");
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT withdrawal_id FROM transfers WHERE withdrawal_id IS NOT NULL")
            .fetch_one(&t.app.db)
            .await
            .expect("a withdrawal id");
    let owner = common::ACCOUNT;
    t.chains.request(
        stored.try_into().expect("32 bytes"),
        owner,
        common::REFUND,
        200_000,
    );
    (
        deposit["id"].as_str().expect("an id").to_owned(),
        id.to_owned(),
    )
}

async fn finish(t: &Test, ids: &(String, String)) {
    let mut last: (Value, Value) = (Value::Null, Value::Null);
    for _ in 0..30 {
        for kind in PASSES {
            pass(t, kind).await;
        }
        outside(t).await;
        last = (
            t.get(&format!("/v1/transfers/{}", ids.0)).await.1,
            t.get(&format!("/v1/transfers/{}", ids.1)).await.1,
        );
        let settled = t.chains.state().orders.values().all(|o| o.settled);
        if last.0["status"] == "completed" && last.1["status"] == "completed" && settled {
            break;
        }
    }
    assert_eq!(last.0["status"], "completed", "{}", last.0);
    assert_eq!(last.1["status"], "completed", "{}", last.1);
    let s = t.chains.state();
    let count = |what: &str| s.effects.iter().filter(|e| e.starts_with(what)).count();
    assert_eq!(
        (
            count("credit"),
            count("approve"),
            count("settle"),
            s.broadcasts
        ),
        (1, 1, 1, 1),
        "{:?}",
        s.effects
    );
    assert!(s.withdrawals.values().all(|w| w.stage == Stage::Approved));
    for transfer in [&last.0, &last.1] {
        assert!(
            !transfer["destination_transaction"].is_null(),
            "completed without a transaction: {transfer}"
        );
    }
    // Every version once, in order.
    for transfer in [&last.0, &last.1] {
        let versions: Vec<u64> = transfer["history"]
            .as_array()
            .expect("history")
            .iter()
            .filter_map(|e| e["version"].as_u64())
            .collect();
        assert_eq!(
            versions,
            (1..=transfer["version"].as_u64().expect("a version")).collect::<Vec<_>>()
        );
    }
    // The payout was sent and then mined. Each has a sentence of its own.
    let said: Vec<&Value> = last.1["history"]
        .as_array()
        .expect("history")
        .iter()
        .filter(|e| e["status"] == "settling")
        .map(|e| &e["detail"])
        .collect();
    assert!(said.windows(2).all(|two| two[0] != two[1]), "{said:?}");
}

#[tokio::test]
async fn without_trouble() {
    let Some(t) = start("plain").await else {
        return;
    };
    let ids = prepare(&t).await;
    finish(&t, &ids).await;
    // The one key of the fake attested the deposit.
    let status = t.get("/v1/status").await.1;
    let member = &status["guardians"]["members"][0];
    assert_eq!(member["last_signed_at"], "2023-11-14T22:15:00Z", "{member}");
    assert!(
        member["last_signed_url"]
            .as_str()
            .is_some_and(|u| u.contains("stellar.expert")),
        "{member}"
    );
}

#[tokio::test]
async fn a_stop_names_who_and_since_when() {
    let Some(t) = start("stops").await else {
        return;
    };
    let stopped = |ledger: u8, at, until| Event::Stopped {
        deposits: false,
        by: format!("G{ledger}"),
        until: Some(until),
        ledger: ledger.into(),
        at: Some(at),
        tx: [ledger; 32],
    };
    t.chains.state().payouts_stop_until = Some(2_000_000_000);
    t.run("snapshot").await;
    let withdrawals = |status: Value| status["directions"][1].clone();
    let unknown = withdrawals(t.get("/v1/status").await.1);
    assert_eq!(
        (&unknown["status"], &unknown["stopped_by"]),
        (&json!("stopped"), &Value::Null)
    );
    // A second watcher extends the first one's stop.
    t.chains.state().events = vec![
        stopped(1, 1_700_000_000, 1_900_000_000),
        stopped(2, 1_700_000_500, 2_000_000_000),
    ];
    t.run("events").await;
    let known = withdrawals(t.get("/v1/status").await.1);
    assert_eq!(known["stopped_by"], "G2");
    assert_eq!(known["since"], "2023-11-14T22:13:20Z");
}

#[tokio::test]
async fn withdrawals_open_once_the_fee_wallet_was_read() {
    let Some(t) = start("unread").await else {
        return;
    };
    // The blocks were not read yet, so nobody knows what the wallet holds.
    t.run("snapshot").await;
    let before = t.get("/v1/status").await.1["directions"].clone();
    assert_eq!(before[0]["status"], "open", "{before}");
    assert_eq!(before[1]["status"], "unavailable", "{before}");
    assert_eq!(before[1]["reason"], "fee_wallet_unread", "{before}");
    t.run("scan").await;
    t.run("snapshot").await;
    let after = t.get("/v1/status").await.1["directions"].clone();
    assert_eq!(after[1]["status"], "open", "{after}");
}

#[tokio::test]
async fn a_withdrawal_can_be_as_large_as_the_reserve_pays() {
    let Some(t) = start("reserve").await else {
        return;
    };
    for (issued, available) in [
        (0, "0"),
        // 5,500 would leave 1,000, and the bridge makes no coin that small.
        (6_000, "0"),
        (10_499, "0"),
        (10_500, "5500"),
        (150_000, "145000"),
        // Here the limit of the bridge is what counts.
        (900_000_000, "300000000"),
    ] {
        t.chains.state().issued = issued;
        t.run("scan").await;
        t.run("snapshot").await;
        let status = t.get("/v1/status").await.1["directions"][1].clone();
        assert_eq!(status["status"], "open", "{status}");
        assert_eq!(status["available"]["units"], available, "{issued} issued");
    }
    // The routes say the same in the decimals of Stellar.
    let route = t.get("/v1/routes").await.1["data"][1].clone();
    assert_eq!(route["available"]["units"], "30000000", "{route}");
}

#[tokio::test]
async fn an_empty_fee_wallet_is_said_and_not_a_loss() {
    let Some(t) = start("unfunded").await else {
        return;
    };
    let ids = prepare(&t).await;
    for coin in t.chains.fee_coins() {
        t.chains.spend(coin.txid, coin.vout);
    }
    for _ in 0..6 {
        for kind in PASSES {
            assert!(!pass(&t, kind).await);
        }
        outside(&t).await;
    }
    let held = t.get(&format!("/v1/transfers/{}", ids.1)).await.1;
    assert_eq!(
        (&held["status"], &held["reason"]),
        (&json!("on_hold"), &json!("fee_wallet_empty")),
        "{held}"
    );
    let status = t.get("/v1/status").await.1;
    let closed = &status["directions"][1];
    assert_eq!(
        (&closed["status"], &closed["reason"]),
        (&json!("unavailable"), &json!("fee_wallet_empty"))
    );
    // A closed direction does not say that something can move.
    assert_eq!(closed["available"]["units"], "0");
    let routes = t.get("/v1/routes").await.1;
    assert_eq!(routes["data"][1]["status"], "paused");
    let body = json!({
        "asset": "btc", "source_chain": "stellar:testnet",
        "destination_chain": "bip122:00000008819873e925422c1ff0f99f7c",
        "amount": { "units": "20000", "decimals": 7 }, "recipient": common::REFUND, "sender": common::ACCOUNT,
    });
    let (code, problem) = t.request("POST", "/v1/transfers", Some(body), None).await;
    assert_eq!(
        (code.as_u16(), &problem["code"]),
        (422, &json!("route_paused")),
        "{problem}"
    );
    t.chains.pay("tb1qfees", 500_000);
    finish(&t, &ids).await;
}

fn address(transfer: &Value) -> String {
    transfer["next_action"]["deposit_address"]["address"]
        .as_str()
        .expect("an address")
        .to_owned()
}

async fn transfer(t: &Test, id: &Value) -> Value {
    t.get(&format!("/v1/transfers/{}", id.as_str().expect("an id")))
        .await
        .1
}

async fn passes(t: &Test) {
    for kind in PASSES {
        assert!(!pass(t, kind).await);
    }
    outside(t).await;
}

#[tokio::test]
async fn a_flood_of_addresses_hides_nobody() {
    let Some(t) = start("flood").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    for i in 0..60 {
        t.deposit(&format!("noise-{i}")).await;
    }
    let real = t.deposit("real").await;
    for i in 60..180 {
        t.deposit(&format!("noise-{i}")).await;
    }
    t.chains.pay(&address(&real), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    assert_eq!(transfer(&t, &real["id"]).await["status"], "confirming");
}

#[tokio::test]
async fn small_deposits_do_not_stand_in_the_way() {
    let Some(t) = start("tiny").await else { return };
    t.run("scan").await;
    t.run("snapshot").await;
    let tiny = t.deposit("tiny").await;
    for _ in 0..200 {
        t.chains.pay(&address(&tiny), 1_000);
    }
    t.chains.mine(3);
    for _ in 0..20 {
        t.run("scan").await;
    }
    t.run("watch").await;
    let good = t.deposit("good").await;
    t.chains.pay(&address(&good), 150_000);
    for _ in 0..8 {
        passes(&t).await;
    }
    assert_eq!(
        transfer(&t, &good["id"]).await["status"],
        "completed",
        "{}",
        transfer(&t, &good["id"]).await
    );
}

#[tokio::test]
async fn a_block_that_disappears_takes_its_deposit_along() {
    let Some(t) = start("reorg").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    t.chains.pay(&address(&deposit), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    assert_eq!(transfer(&t, &deposit["id"]).await["status"], "confirming");
    t.chains.reorg(1);
    t.run("scan").await;
    let after = transfer(&t, &deposit["id"]).await;
    assert_eq!(
        (&after["status"], &after["reason"]),
        (
            &json!("awaiting_funds"),
            &json!("source_transaction_dropped")
        )
    );
    let coins: i64 = sqlx::query_scalar("SELECT count(*) FROM coins WHERE sats = 150000")
        .fetch_one(&t.app.db)
        .await
        .expect("coins");
    assert_eq!(coins, 0);
}

#[tokio::test]
async fn an_old_coin_of_the_vault_is_never_forgotten() {
    let Some(t) = start("vault").await else {
        return;
    };
    t.run("scan").await;
    let oldest = t.chains.pay("tb1qvault", 900_000);
    for _ in 0..59 {
        t.chains.pay("tb1qvault", 10_000);
    }
    for _ in 0..6 {
        t.run("scan").await;
    }
    t.run("snapshot").await;
    let reserves = t.get("/v1/reserves").await.1;
    assert_eq!(
        reserves["data"][0]["locked"]["amount"]["units"], "1490000",
        "{reserves}"
    );
    let offered = work::deposits::spendable(&t.app).await.expect("coins");
    assert_eq!((offered.len(), offered[0].txid), (60, oldest));
}

#[tokio::test]
async fn a_payout_that_waits_offers_more() {
    let Some(t) = start("bump").await else { return };
    let ids = prepare(&t).await;
    t.chains.state().min_rate = 7;
    for _ in 0..30 {
        passes(&t).await;
    }
    let rate = t.chains.state().orders.values().map(|o| o.rate).max();
    assert_eq!(rate, Some(8), "2, then 4, then 8");
    finish(&t, &ids).await;
}

/// Ten withdrawals, requested on Stellar.
async fn ten(t: &Test) -> Vec<[u8; 32]> {
    t.run("scan").await;
    t.chains.pay("tb1qvault", 10_000_000);
    t.run("scan").await;
    t.run("snapshot").await;
    let ids: Vec<[u8; 32]> = (1..=10).map(|i| [i; 32]).collect();
    for id in &ids {
        t.chains
            .request(*id, common::ACCOUNT, common::REFUND, 200_000);
    }
    t.run("events").await;
    ids
}

#[tokio::test]
async fn one_record_pays_everybody_and_a_bad_request_holds_up_nobody() {
    let Some(t) = start("batch").await else {
        return;
    };
    let ids = ten(&t).await;
    t.run("withdrawals").await;
    let paid: Vec<usize> = t
        .chains
        .state()
        .orders
        .values()
        .map(|o| o.withdrawals.len())
        .collect();
    assert_eq!(paid, [ids.len()]);

    let Some(t) = start("bad_request").await else {
        return;
    };
    let ids = ten(&t).await;
    t.chains.state().refused_ids.insert(ids[0]);
    for _ in 0..10 {
        t.run("withdrawals").await;
    }
    let s = t.chains.state();
    assert_eq!(s.orders.len(), 9);
    assert!(s.orders.values().all(|o| !o.withdrawals.contains(&ids[0])));
}

#[tokio::test]
async fn unsigned_records_do_not_hide_a_payout() {
    let Some(t) = start("turns").await else {
        return;
    };
    t.run("snapshot").await;
    for i in 0..50u8 {
        t.chains.state().events.push(Event::Approved {
            ids: vec![[i; 32]],
            order: [100 + i; 32],
            tx: [i; 32],
        });
    }
    t.run("events").await;
    t.chains.state().events.push(Event::Approved {
        ids: vec![[200; 32]],
        order: [9; 32],
        tx: [201; 32],
    });
    t.run("events").await;
    let shown = json!("09".repeat(32));
    let mut found = false;
    for _ in 0..2 {
        let work = t.get("/relay/v1/work").await.1;
        found |= work["orders"]
            .as_array()
            .is_some_and(|o| o.contains(&shown));
    }
    assert!(found);
}

#[tokio::test]
async fn a_minted_deposit_is_not_completed_without_its_transaction() {
    let Some(t) = start("silent").await else {
        return;
    };
    let ids = prepare(&t).await;
    t.chains.state().silent_credits = true;
    // The events say which transaction it was, so they are held back.
    for _ in 0..6 {
        for kind in PASSES.into_iter().filter(|k| *k != "events") {
            pass(&t, kind).await;
        }
        outside(&t).await;
    }
    let deposit = t.get(&format!("/v1/transfers/{}", ids.0)).await.1;
    assert_ne!(deposit["status"], "completed", "{deposit}");
    t.chains.state().silent_credits = false;
    finish(&t, &ids).await;
}

#[tokio::test]
async fn a_refund_smaller_than_the_smallest_deposit_is_not_ours_to_pay() {
    let Some(t) = start("cheap").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("tiny").await;
    let txid = t.chains.pay(&address(&deposit), 1_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    // Somebody records the refund directly on Stellar.
    let id: [u8; 32] = work::deposits::message_id(&txid, 0)
        .try_into()
        .expect("32 bytes");
    let order = [5; 32];
    {
        let mut s = t.chains.state();
        s.cheap.insert(order);
        s.orders.insert(
            order,
            Order {
                withdrawals: vec![id],
                ..Order::default()
            },
        );
        s.events.push(Event::Approved {
            ids: vec![id],
            order,
            tx: [6; 32],
        });
    }
    for _ in 0..3 {
        passes(&t).await;
    }
    assert_eq!(t.chains.state().broadcasts, 0);
    let after = transfer(&t, &deposit["id"]).await;
    assert_eq!(
        (&after["status"], &after["reason"]),
        (&json!("on_hold"), &json!("below_minimum")),
        "{after}"
    );
    assert_eq!(after["next_action"]["type"], "claim_refund");
}

#[tokio::test]
async fn killed_at_every_call_to_a_chain() {
    killed_everywhere("killed", false).await;
}

/// Ledgers close only for `sent`, so that it is the one to find out what became of every transaction.
#[tokio::test]
async fn killed_at_every_call_while_ledgers_take_their_time() {
    killed_everywhere("killed_slow", true).await;
}

async fn killed_everywhere(name: &str, slow: bool) {
    let Some(t) = start(name).await else {
        return;
    };
    let ids = prepare(&t).await;
    let mut killed = 0;
    // The n-th call from now on kills whatever pass makes it, then the next kill point is a few calls on.
    for _ in 0..25 {
        for kind in PASSES {
            let mut at = 1;
            loop {
                let target = t.chains.state().calls + at;
                t.chains.state().die_at = Some(target);
                t.chains.state().hold = slow && kind != "sent";
                let died = pass(&t, kind).await;
                t.chains.state().die_at = None;
                if !died {
                    break;
                }
                killed += 1;
                at += 1;
            }
        }
        outside(&t).await;
    }
    t.chains.state().hold = false;
    assert!(killed > 100, "only {killed} kills");
    finish(&t, &ids).await;
}

/// A deposit whose credit is sent and not in a ledger yet.
async fn credit_on_its_way(t: &Test) -> String {
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    t.chains.pay(&address(&deposit), 150_000);
    t.chains.state().hold = true;
    for _ in 0..30 {
        for kind in PASSES {
            if t.chains.state().sends == 0 {
                t.run(kind).await;
            }
        }
        if t.chains.state().sends > 0 {
            let id = &deposit["id"];
            assert_eq!(transfer(t, id).await["status"], "settling");
            return id.as_str().expect("an id").to_owned();
        }
        outside(t).await;
    }
    panic!("no credit was sent");
}

async fn all_jobs_due_soon(t: &Test) {
    work::seed(&t.app).await.expect("jobs");
    sqlx::query("UPDATE jobs SET run_at = now() + interval '10 seconds'")
        .execute(&t.app.db)
        .await
        .expect("later");
}

async fn due(t: &Test) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM jobs WHERE run_at <= now() ORDER BY kind")
        .fetch_all(&t.app.db)
        .await
        .expect("jobs")
}

async fn state_of_the_transaction(t: &Test) -> String {
    sqlx::query_scalar("SELECT state FROM chain_txs")
        .fetch_one(&t.app.db)
        .await
        .expect("one transaction")
}

#[tokio::test]
async fn an_applied_transaction_is_found_by_looking_and_wakes_who_waits() {
    let Some(t) = start("looked").await else {
        return;
    };
    let id = credit_on_its_way(&t).await;
    all_jobs_due_soon(&t).await;
    t.run("sent").await;
    assert_eq!(state_of_the_transaction(&t).await, "open");
    assert!(due(&t).await.is_empty());

    t.chains.state().hold = false;
    t.run("sent").await;
    assert_eq!(state_of_the_transaction(&t).await, "applied");
    assert_eq!(due(&t).await, ["credit", "payouts", "withdrawals"]);
    t.run("credit").await;
    let done = transfer(&t, &json!(id)).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(t.chains.state().sends, 1, "nothing was sent again");
}

#[tokio::test]
async fn a_job_that_is_woken_while_it_runs_runs_again() {
    let Some(t) = start("running").await else {
        return;
    };
    let pause = std::time::Duration::from_secs(5);
    all_jobs_due_soon(&t).await;
    sqlx::query("UPDATE jobs SET run_at = now() - interval '1 second' WHERE kind = 'credit'")
        .execute(&t.app.db)
        .await
        .expect("due");
    // Shorter than some pauses, as if the worker had been at it for long.
    let lease = std::time::Duration::from_secs(10);
    let claim = async || work::queue::claim(&t.app.db, lease).await.expect("a queue");
    let running = claim().await.expect("the credits");
    assert_eq!(running.kind, "credit");
    let kinds = ["credit", "withdrawals"].map(String::from);
    work::queue::wake(&t.app.db, &kinds).await.expect("woken");
    // Nobody else gets the one that runs, and it comes back without its pause.
    assert_eq!(due(&t).await, ["withdrawals"]);
    let back = async |job: work::queue::Job| {
        let given = work::queue::again(&t.app.db, &job, pause, None).await;
        given.expect("given back");
    };
    back(running).await;
    assert_eq!(due(&t).await, ["credit", "withdrawals"]);
    // Once.
    for _ in 0..2 {
        back(claim().await.expect("a job that is due")).await;
    }
    assert!(due(&t).await.is_empty());
}

#[tokio::test]
async fn an_answer_that_never_arrives() {
    let Some(t) = start("lost").await else { return };
    let ids = prepare(&t).await;
    for _ in 0..8 {
        for kind in PASSES {
            t.chains.state().lose_answer = true;
            pass(&t, kind).await;
        }
        outside(&t).await;
    }
    t.chains.state().lose_answer = false;
    finish(&t, &ids).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_workers_at_once() {
    let Some(t) = start("two").await else { return };
    let ids = prepare(&t).await;
    let t = Arc::new(t);
    for _ in 0..12 {
        for kind in PASSES {
            let (a, b) = tokio::join!(pass(&t, kind), pass(&t, kind));
            assert!(!a && !b);
        }
        outside(&t).await;
    }
    finish(&t, &ids).await;
}

#[tokio::test]
async fn a_claimed_job_belongs_to_one_worker_and_comes_back() {
    let Some(t) = start("queue").await else {
        return;
    };
    work::seed(&t.app).await.expect("jobs");
    let lease = std::time::Duration::from_secs(60);
    let claim = || work::queue::claim(&t.app.db, lease);
    let mut taken = Vec::new();
    while let Some(job) = claim().await.expect("claim") {
        taken.push(job);
    }
    assert_eq!(taken.len(), 9);
    // A minute without a word from one of the workers.
    let stale = &taken[4];
    sqlx::query("UPDATE jobs SET run_at = run_at - interval '60 seconds' WHERE id = $1")
        .bind(stale.id)
        .execute(&t.app.db)
        .await
        .expect("time passes");
    let again = claim().await.expect("claim").expect("the lease ran out");
    assert_eq!(again.id, stale.id);
    assert!(
        !work::queue::finish(&t.app.db, stale).await.expect("finish"),
        "the late worker writes nothing"
    );
    assert!(
        work::queue::finish(&t.app.db, &again)
            .await
            .expect("finish")
    );
}

/// What the public list shows, for an address or for everybody.
async fn listed(t: &Test, query: &str) -> Vec<Value> {
    let page = t.get(&format!("/v1/transfers{query}")).await.1;
    page["data"].as_array().expect("a list").clone()
}

#[tokio::test]
async fn an_address_is_not_listed_before_it_is_paid() {
    let Some(t) = start("unlisted").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    t.withdrawal("out").await;
    let mine = format!("?address={}", common::ACCOUNT);
    assert_eq!(listed(&t, "").await, [] as [Value; 0]);
    assert_eq!(listed(&t, &mine).await, [] as [Value; 0]);
    t.chains.pay(&address(&deposit), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    assert_eq!(listed(&t, "").await[0]["id"], deposit["id"]);
    assert_eq!(listed(&t, &mine).await.len(), 1);
}

#[tokio::test]
async fn nobody_can_take_the_place_of_a_deposit() {
    let Some(t) = start("squatted").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let first = t.deposit("in").await;
    t.chains.pay(&address(&first), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    // A second payment to the same address, and somebody who saw it coming.
    let txid = t.chains.pay_unmined(&address(&first), 90_000);
    t.deposit(&format!("btc:{}:0", hex::encode(txid))).await;
    for _ in 0..8 {
        passes(&t).await;
    }
    assert_eq!(t.chains.state().credited.len(), 2);
}

#[tokio::test]
async fn a_payment_too_small_does_not_keep_the_transfer() {
    let Some(t) = start("dust").await else { return };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let small = t.chains.pay(&address(&deposit), 1_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    let held = transfer(&t, &deposit["id"]).await;
    assert_eq!(held["reason"], "below_minimum", "{held}");
    t.chains.pay(&address(&deposit), 150_000);
    for _ in 0..8 {
        passes(&t).await;
    }
    let done = transfer(&t, &deposit["id"]).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["amounts"]["sent"]["units"], "150000");
    // The small one is still to be found, with the way back.
    let all = listed(&t, &format!("?address={}", address(&deposit))).await;
    let mut display = small;
    display.reverse();
    let other = all
        .iter()
        .find(|x| x["source_transaction"]["hash"] == hex::encode(display))
        .expect("the small one");
    assert_eq!(other["next_action"]["type"], "claim_refund", "{other}");
}

#[tokio::test]
async fn what_arrives_after_the_day_is_not_lost() {
    let Some(t) = start("late").await else { return };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let withdrawal = t.withdrawal("out").await;
    sqlx::query("UPDATE transfers SET expires_at = now() - interval '1 hour'")
        .execute(&t.app.db)
        .await
        .expect("a day passes");
    t.run("watch").await;
    t.run("withdrawals").await;
    for id in [&deposit["id"], &withdrawal["id"]] {
        assert_eq!(transfer(&t, id).await["status"], "expired");
    }
    t.chains.pay(&address(&deposit), 150_000);
    let id: Vec<u8> =
        sqlx::query_scalar("SELECT withdrawal_id FROM transfers WHERE withdrawal_id IS NOT NULL")
            .fetch_one(&t.app.db)
            .await
            .expect("a withdrawal id");
    let id = id.try_into().expect("32 bytes");
    t.chains
        .request(id, common::ACCOUNT, common::REFUND, 200_000);
    let text = |v: &Value| v["id"].as_str().expect("an id").to_owned();
    finish(&t, &(text(&deposit), text(&withdrawal))).await;
}

#[tokio::test]
async fn a_dropped_deposit_leaves_its_transfer_free() {
    let Some(t) = start("replaced").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    t.chains.pay(&address(&deposit), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    t.chains.reorg(1);
    t.run("scan").await;
    t.run("scan").await;
    let dropped = transfer(&t, &deposit["id"]).await;
    assert_eq!(
        (&dropped["status"], &dropped["reason"]),
        (
            &json!("awaiting_funds"),
            &json!("source_transaction_dropped")
        ),
        "{dropped}"
    );
    // The wallet pays with another transaction.
    t.chains.pay(&address(&deposit), 150_000);
    for _ in 0..8 {
        passes(&t).await;
    }
    let done = transfer(&t, &deposit["id"]).await;
    assert_eq!(done["status"], "completed", "{done}");
}

#[tokio::test]
async fn deposits_that_come_back_find_their_transfers() {
    let Some(t) = start("back").await else { return };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let announced = async || transfer(&t, &deposit["id"]).await;
    let read = async || {
        t.run("scan").await;
        t.run("scan").await;
        t.run("watch").await;
    };
    // Dust first, then what counts, and then both again after a reorganisation.
    t.chains.pay(&address(&deposit), 1_000);
    read().await;
    assert_eq!(announced().await["reason"], "below_minimum");
    t.chains.pay(&address(&deposit), 150_000);
    read().await;
    assert_eq!(announced().await["amounts"]["sent"]["units"], "150000");
    let gone = t.chains.reorg(2);
    read().await;
    let dropped = announced().await;
    assert_eq!(dropped["reason"], "source_transaction_dropped", "{dropped}");
    assert!(dropped["amounts"]["sent"].is_null(), "{dropped}");
    t.chains.include(gone);
    for _ in 0..8 {
        passes(&t).await;
    }
    let done = announced().await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["amounts"]["sent"]["units"], "150000");
    assert_eq!(
        listed(&t, &format!("?address={}", address(&deposit)))
            .await
            .len(),
        2
    );
}

#[tokio::test]
async fn a_returned_small_payment_gives_the_transfer_back_too() {
    let Some(t) = start("tiny_back").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let small = t.chains.pay(&address(&deposit), 1_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    // Somebody records its refund on Stellar before the real payment arrives.
    let id: [u8; 32] = work::deposits::message_id(&small, 0)
        .try_into()
        .expect("32 bytes");
    let order = [5; 32];
    {
        let mut s = t.chains.state();
        s.cheap.insert(order);
        s.orders.insert(order, Order::default());
        s.events.push(Event::Approved {
            ids: vec![id],
            order,
            tx: [6; 32],
        });
    }
    t.run("events").await;
    t.chains.pay(&address(&deposit), 150_000);
    for _ in 0..8 {
        passes(&t).await;
    }
    let done = transfer(&t, &deposit["id"]).await;
    assert_eq!(done["status"], "completed", "{done}");
    let (status, refund): (String, Option<Vec<u8>>) =
        sqlx::query_as("SELECT status, refund_tx FROM transfers WHERE source_tx = $1")
            .bind(small.as_slice())
            .fetch_one(&t.app.db)
            .await
            .expect("the small one");
    assert_eq!((status.as_str(), refund), ("on_hold", Some(order.to_vec())));
}

#[tokio::test]
async fn a_small_payment_that_was_returned_keeps_its_transfer() {
    let Some(t) = start("tiny_done").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let small = t.chains.pay(&address(&deposit), 1_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    // Somebody records its refund on Stellar, signs it and sends it.
    let id: [u8; 32] = work::deposits::message_id(&small, 0)
        .try_into()
        .expect("32 bytes");
    let order = [5; 32];
    {
        let mut s = t.chains.state();
        s.cheap.insert(order);
        let mined = Order {
            confirmations: Some(3),
            ..Order::default()
        };
        s.orders.insert(order, mined);
        s.events.push(Event::Approved {
            ids: vec![id],
            order,
            tx: [6; 32],
        });
    }
    for _ in 0..4 {
        passes(&t).await;
    }
    assert_eq!(transfer(&t, &deposit["id"]).await["status"], "refunded");
    let real = t.chains.pay(&address(&deposit), 150_000);
    for _ in 0..8 {
        passes(&t).await;
    }
    // What is over stays as it was, and the next payment has a transfer of its own.
    let first = transfer(&t, &deposit["id"]).await;
    assert_eq!(first["status"], "refunded", "{first}");
    assert_eq!(first["amounts"]["sent"]["units"], "1000", "{first}");
    let status: String = sqlx::query_scalar("SELECT status FROM transfers WHERE source_tx = $1")
        .bind(real.as_slice())
        .fetch_one(&t.app.db)
        .await
        .expect("the real one");
    assert_eq!(status, "completed");
}

#[tokio::test]
async fn a_payment_with_a_higher_fee_keeps_its_transfer() {
    let Some(t) = start("higher_fee").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    // The new transaction is seen while it waits, or only once it is in a block.
    for (key, in_block) in [("waits", false), ("mined", true)] {
        let deposit = t.deposit(key).await;
        t.chains.pay_unmined(&address(&deposit), 150_000);
        t.run("watch").await;
        assert_eq!(transfer(&t, &deposit["id"]).await["step"], "seen");
        t.chains.replaced();
        if in_block {
            t.chains.pay(&address(&deposit), 140_000);
            t.run("scan").await;
        } else {
            t.chains.pay_unmined(&address(&deposit), 140_000);
        }
        t.run("watch").await;
        for _ in 0..8 {
            passes(&t).await;
        }
        let done = transfer(&t, &deposit["id"]).await;
        assert_eq!(done["amounts"]["sent"]["units"], "140000", "{done}");
        assert_eq!(done["status"], "completed", "{done}");
    }
}

#[tokio::test]
async fn a_refund_that_lost_its_coin_names_the_new_payment() {
    let Some(t) = start("refund_again").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let txid = t.chains.pay(&address(&deposit), 150_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    let id: [u8; 32] = work::deposits::message_id(&txid, 0)
        .try_into()
        .expect("32 bytes");
    let refund = |order: [u8; 32]| {
        let mut s = t.chains.state();
        s.orders.insert(order, Order::default());
        s.events.push(Event::Approved {
            ids: vec![id],
            order,
            tx: order,
        });
    };
    let named = async || {
        let hash: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT refund_tx FROM transfers WHERE source_tx = $1")
                .bind(txid.as_slice())
                .fetch_one(&t.app.db)
                .await
                .expect("the deposit");
        hash
    };
    refund([5; 32]);
    t.run("events").await;
    assert_eq!(named().await, Some(vec![5; 32]));
    // The new record may be read before or after we learn that the old one is lost.
    t.chains.state().lost.insert([5; 32]);
    t.run("payouts").await;
    assert_eq!(named().await, None);
    refund([6; 32]);
    t.run("events").await;
    refund([7; 32]);
    t.run("events").await;
    t.chains.state().lost.insert([6; 32]);
    t.run("payouts").await;
    assert_eq!(named().await, Some(vec![7; 32]));
}

#[tokio::test]
async fn no_payout_spends_what_a_miner_just_got() {
    let Some(t) = start("coinbase").await else {
        return;
    };
    // A block reward, far larger than everything else, to the fee wallet and to the vault.
    for address in ["tb1qfees", "tb1qvault"] {
        t.chains.reward(address, 5_000_000_000);
    }
    let ids = prepare(&t).await;
    t.run("scan").await;
    finish(&t, &ids).await;
    let young: Vec<_> = t.chains.state().rewards.clone();
    let s = t.chains.state();
    assert!(
        s.orders
            .values()
            .flat_map(|o| &o.fees)
            .all(|(txid, _)| !young.contains(txid)),
        "the child spends a block reward that is not 100 blocks old"
    );
    assert!(s.offered.iter().all(|c| !young.contains(&c.txid)));
}

#[tokio::test]
async fn a_deposit_from_a_miner_waits_for_a_hundred_blocks() {
    let Some(t) = start("mined").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    t.chains.reward(&address(&deposit), 150_000);
    for _ in 0..6 {
        passes(&t).await;
    }
    let waiting = transfer(&t, &deposit["id"]).await;
    assert_eq!(waiting["status"], "confirming", "{waiting}");
    t.chains.mine(100);
    for _ in 0..16 {
        passes(&t).await;
    }
    let done = transfer(&t, &deposit["id"]).await;
    assert_eq!(done["status"], "completed", "{done}");
}

#[tokio::test]
async fn signatures_that_expire_apart_are_no_quorum() {
    let Some(t) = start("apart").await else {
        return;
    };
    t.chains.state().threshold = Some(2);
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("in").await;
    let txid = t.chains.pay(&address(&deposit), 150_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    t.run("snapshot").await;
    let mut display = txid;
    display.reverse();
    for expiry in [common::expiry(1), common::expiry(2)] {
        let body = json!({
            "txid": hex::encode(display), "vout": 0, "guardian_set": 1, "expiry": expiry,
            "key": hex::encode(GUARDIAN), "signature": hex::encode(attestation_of(&GUARDIAN, &txid)),
        });
        let (status, answer) = t
            .request("POST", "/relay/v1/attestations", Some(body), None)
            .await;
        assert_eq!(status, 204, "{answer}");
    }
    let work = t.get("/relay/v1/work").await.1;
    assert_eq!(work["deposits"].as_array().map(Vec::len), Some(1), "{work}");
}

#[tokio::test]
async fn an_order_that_cannot_be_paid_is_put_away() {
    let Some(t) = start("put_away").await else {
        return;
    };
    let ids = prepare(&t).await;
    // Until the payout is recorded, and no signature is there yet.
    while t.chains.state().orders.is_empty() {
        for kind in PASSES {
            pass(&t, kind).await;
        }
        t.chains.mine(1);
    }
    let lost = *t.chains.state().orders.keys().next().expect("an order");
    // Its coin was spent by something else. The bridge owes the withdrawal again.
    {
        let mut s = t.chains.state();
        s.lost.insert(lost);
        for w in s.withdrawals.values_mut() {
            w.stage = Stage::Requested;
        }
        // And a refund that is worth less than its fee.
        s.cheap.insert([5; 32]);
        s.orders.insert([5; 32], Order::default());
        s.events.push(Event::Approved {
            ids: vec![[8; 32]],
            order: [5; 32],
            tx: [6; 32],
        });
    }
    t.run("events").await;
    t.run("payouts").await;
    let open: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT txid FROM orders WHERE state IN ('signing','broadcast','mined')",
    )
    .fetch_all(&t.app.db)
    .await
    .expect("orders");
    assert_eq!(open, [] as [Vec<u8>; 0]);
    let again = transfer(&t, &json!(ids.1)).await;
    assert_eq!(
        (&again["status"], &again["step"]),
        (&json!("authorizing"), &json!("requested")),
        "{again}"
    );
    assert!(again["destination_transaction"].is_null(), "{again}");
}

#[tokio::test]
async fn old_readings_give_no_instructions() {
    let Some(t) = start("stale").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    sqlx::query("UPDATE snapshots SET observed_at = now() - interval '20 minutes'")
        .execute(&t.app.db)
        .await
        .expect("time passes");
    let body = json!({
        "asset": "btc", "source_chain": "bip122:00000008819873e925422c1ff0f99f7c",
        "destination_chain": "stellar:testnet", "amount": { "units": "150000", "decimals": 8 },
        "recipient": common::ACCOUNT, "refund_address": common::REFUND,
    });
    let (status, problem) = t.request("POST", "/v1/transfers", Some(body), None).await;
    assert_eq!(
        (status.as_u16(), &problem["code"]),
        (503, &json!("chain_unavailable")),
        "{problem}"
    );
}
