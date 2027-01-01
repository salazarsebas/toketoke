//! Deposits and withdrawals of the routes from start to end, and what can go wrong on the way.

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/routes.rs"]
mod routes;

use common::ACCOUNT;
use routes::{MAXIMUM, address, burn, guardians, read, settle, start_routes, sweeps, take_in};
use serde_json::{Value, json};
use toketoke_server::chain::fake::LEDGER;
use toketoke_server::{routes::work::same_gateways, work};

const UNITS: u64 = 500_000;

async fn count(t: &common::Test, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&t.app.db)
        .await
        .expect("a count")
}

/// What the API says about the coins behind the tokens of the first route.
async fn reserve(t: &common::Test) -> Value {
    t.get("/v1/reserves").await.1["data"][1].clone()
}

#[tokio::test]
async fn a_deposit_and_a_withdrawal_from_start_to_end() {
    let Some((t, networks)) = start_routes("route_plain", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    assert_eq!(deposit["next_action"]["type"], "send_to_address");
    assert_eq!(deposit["next_action"]["amount"], eth.external(UNITS));
    eth.vault.pay(address(&deposit), UNITS);
    t.run(&eth.kind()).await;
    assert_eq!(read(&t, &deposit).await["status"], "confirming");
    assert!(
        eth.vault.net().effects.is_empty(),
        "no sweep without both groups"
    );
    sweeps(&t, &networks, &[0, 1]).await;
    t.run(&eth.kind()).await;
    eth.vault.finalize();
    t.run(&eth.kind()).await;
    assert_eq!(read(&t, &deposit).await["status"], "authorizing");
    settle(&t, &networks).await;
    let done = read(&t, &deposit).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["amounts"]["received"]["units"], "499000");
    assert!(
        done["source_transaction"]["hash"]
            .as_str()
            .is_some_and(|h| h.starts_with("0x"))
    );
    assert!(!done["destination_transaction"].is_null(), "{done}");

    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    assert_eq!(withdrawal["next_action"]["function"], "withdraw");
    burn(&t, eth, &withdrawal, 200_000).await;
    t.run(&eth.kind()).await;
    assert_eq!(read(&t, &withdrawal).await["status"], "authorizing");
    guardians(&t, &networks, &[0, 1]).await;
    t.run(&eth.kind()).await;
    t.run(&eth.kind()).await;
    let sent = read(&t, &withdrawal).await;
    assert_eq!(
        sent["status"], "settling",
        "not before it cannot be undone: {sent}"
    );
    eth.vault.finalize();
    t.run(&eth.kind()).await;
    let done = read(&t, &withdrawal).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["amounts"]["received"], eth.external(199_000));
    assert_eq!(
        done["destination_transaction"]["hash"],
        sent["destination_transaction"]["hash"]
    );
    settle(&t, &networks).await;
    let effects = eth.vault.net().effects.clone();
    assert_eq!(effects, ["sweep 500000", "release 199000"]);
    assert_eq!(t.chains.state().route_credits.len(), 1);
    // A transaction is found by its id.
    let hash = done["destination_transaction"]["hash"]
        .as_str()
        .expect("a hash");
    let found = t
        .get(&format!("/v1/transactions/eip155:11155111/{hash}"))
        .await
        .1;
    assert_eq!(found["result"], "tracked", "{found}");
    let mine = t.get("/v1/transfers?address=0x0505050505050505050505050505050505050505050505050505050505050505").await.1;
    assert_eq!(mine["data"].as_array().map(Vec::len), Some(1), "{mine}");
}

#[tokio::test]
async fn a_second_deposit_to_the_same_address_has_its_own_transfer() {
    let Some((t, networks)) = start_routes("route_second", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    settle(&t, &networks).await;
    // More than one deposit can hold becomes two.
    eth.vault.pay(address(&deposit), MAXIMUM + UNITS);
    settle(&t, &networks).await;
    assert_eq!(t.chains.state().route_credits.len(), 3);
    let page = t
        .get(&format!("/v1/transfers?address={}", address(&deposit)))
        .await
        .1;
    let data = page["data"].as_array().cloned().unwrap_or_default();
    assert_eq!(data.len(), 3, "{page}");
    assert!(data.iter().all(|d| d["status"] == "completed"), "{page}");
}

#[tokio::test]
async fn what_was_stored_is_sent_after_a_crash() {
    let Some((t, networks)) = start_routes("route_crash", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    sweeps(&t, &networks, &[0, 1]).await;
    eth.vault.net().crash = true;
    let app = t.app.clone();
    let killed = tokio::spawn(async move {
        work::run(&app, "route:eth")
            .await
            .map_err(|e| e.to_string())
    })
    .await;
    assert!(killed.is_err());
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_txs WHERE state = 'open'").await,
        1
    );
    assert!(eth.vault.net().effects.is_empty());
    settle(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["status"], "completed");
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_txs").await,
        1,
        "the same bytes"
    );
}

#[tokio::test]
async fn a_dead_a_failed_and_a_lost_transaction() {
    let Some((t, networks)) = start_routes("route_dead", &["sol"]).await else {
        return;
    };
    let sol = &networks[0];
    let deposit = sol.deposit(&t, "in", ACCOUNT, UNITS).await;
    sol.vault.pay(address(&deposit), UNITS);
    sol.vault.net().die = 1;
    settle(&t, &networks).await;
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_txs WHERE state = 'dead'").await,
        1
    );
    assert_eq!(read(&t, &deposit).await["status"], "completed");

    let withdrawal = sol.withdrawal(&t, "out", 200_000).await;
    burn(&t, sol, &withdrawal, 200_000).await;
    sol.vault.net().fail = 1;
    settle(&t, &networks).await;
    assert_eq!(read(&t, &withdrawal).await["status"], "settling");
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_txs WHERE state = 'failed'").await,
        1
    );
    // A failed one is tried again after a while, and this one gets lost on the way a few times.
    sqlx::query("UPDATE route_txs SET created_at = created_at - interval '2 minutes'")
        .execute(&t.app.db)
        .await
        .expect("older");
    sol.vault.net().lose = 3;
    settle(&t, &networks).await;
    assert_eq!(read(&t, &withdrawal).await["status"], "completed");
    assert_eq!(sol.vault.net().effects, ["sweep 500000", "release 199000"]);
}

#[tokio::test]
async fn deposits_without_end_do_not_hold_up_a_withdrawal() {
    let Some((t, networks)) = start_routes("route_turns", &["sol"]).await else {
        return;
    };
    let sol = &networks[0];
    let mut deposits = Vec::new();
    for key in ["a", "b", "c", "d"] {
        deposits.push(sol.deposit(&t, key, ACCOUNT, UNITS).await);
    }
    let withdrawal = sol.withdrawal(&t, "out", 200_000).await;
    burn(&t, sol, &withdrawal, 200_000).await;
    let pay = || {
        for deposit in &deposits {
            sol.vault.pay(address(deposit), UNITS);
        }
    };
    t.run("route:sol").await;
    // Both are ready to go: the sweeps and the release.
    pay();
    t.run("route:sol").await;
    guardians(&t, &networks, &[0, 1]).await;
    sol.vault.net().slow = true;
    for _ in 0..3 {
        t.run("route:sol").await;
        pay();
    }
    let effects = sol.vault.net().effects.clone();
    assert_eq!(effects, ["sweep 1000000", "release 199000"]);
}

#[tokio::test]
async fn a_deposit_counts_without_the_name_of_its_transaction() {
    let Some((t, networks)) = start_routes("route_nameless", &["sol"]).await else {
        return;
    };
    let sol = &networks[0];
    sol.vault.net().nameless = true;
    let deposit = sol.deposit(&t, "in", ACCOUNT, UNITS).await;
    sol.vault.pay(address(&deposit), UNITS);
    settle(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["status"], "completed");
    let ours = "SELECT count(*) FROM route_deposits d JOIN route_txs t ON t.tx = d.tx";
    assert_eq!(count(&t, ours).await, 1, "it was our sweep");
}

#[tokio::test]
async fn a_chain_that_goes_back_gets_the_same_transaction_again() {
    let Some((t, networks)) = start_routes("route_back", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    t.run("route:eth").await;
    guardians(&t, &networks, &[0, 1]).await;
    t.run("route:eth").await;
    eth.vault.rollback();
    assert_eq!(read(&t, &withdrawal).await["status"], "settling");
    t.run("route:eth").await;
    eth.vault.finalize();
    t.run("route:eth").await;
    assert_eq!(read(&t, &withdrawal).await["status"], "completed");
    assert_eq!(count(&t, "SELECT count(*) FROM route_txs").await, 1);
}

#[tokio::test]
async fn a_wrong_signature_is_refused() {
    let Some((t, networks)) = start_routes("route_wrong", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    take_in(&t, &networks).await;
    let work = t.get("/relay/v1/work").await.1;
    let credit = &work["credits"][0];
    assert_eq!(credit["asset"], "eth", "{work}");
    let post =
        async |path: &str, body: Value| t.request("POST", path, Some(body), None).await.0.as_u16();
    let good = eth.attestation(credit, 0, 1).await;
    for (field, value) in [
        ("expiry", json!(common::expiry(1))),
        ("signature", json!("00".repeat(64))),
    ] {
        let mut wrong = good.clone();
        wrong[field] = value;
        assert_eq!(
            post("/relay/v1/route-attestations", wrong).await,
            403,
            "{field}"
        );
    }
    // A guardian of the other group signing for this registry, and somebody who is none.
    let other = eth.attestation(credit, 0, 11).await;
    assert_eq!(post("/relay/v1/route-attestations", other).await, 403);
    let nobody = eth.attestation(credit, 0, 99).await;
    assert_eq!(post("/relay/v1/route-attestations", nobody).await, 403);
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_attestations").await,
        0
    );

    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    t.run("route:eth").await;
    let work = t.get("/relay/v1/work").await.1;
    let id = work["releases"][0]["id"].as_str().expect("a release");
    let mut wrong = eth.signature(&t, id, 1).await;
    wrong["signature"] = eth.signature(&t, id, 2).await["signature"].clone();
    assert_eq!(post("/relay/v1/route-signatures", wrong).await, 403);
    let outsider = eth.signature(&t, id, 99).await;
    assert_eq!(post("/relay/v1/route-signatures", outsider).await, 403);
    assert_eq!(count(&t, "SELECT count(*) FROM route_signatures").await, 0);
}

#[tokio::test]
async fn a_missing_trustline_is_asked_for_and_then_the_deposit_goes_on() {
    let Some((t, networks)) = start_routes("route_trust", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    t.chains.state().trustless.insert(ACCOUNT.into());
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    settle(&t, &networks).await;
    let waits = read(&t, &deposit).await;
    assert_eq!(waits["status"], "action_required", "{waits}");
    assert_eq!(waits["reason"], "trustline_missing");
    assert_eq!(waits["next_action"]["type"], "add_trustline");
    t.chains.state().trustless.clear();
    t.chains.state().room = Some(1);
    settle(&t, &networks).await;
    let held = read(&t, &deposit).await;
    assert_eq!(
        (&held["status"], &held["reason"]),
        (&json!("on_hold"), &json!("limit_reached"))
    );
    t.chains.state().room = None;
    settle(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["status"], "completed");
}

#[tokio::test]
async fn one_group_alone_changes_nothing() {
    let Some((t, networks)) = start_routes("route_quorum", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    for _ in 0..4 {
        t.run("route:eth").await;
        eth.vault.finalize();
        guardians(&t, &networks, &[0]).await;
    }
    // One group has nothing swept, so the coins can still be taken back.
    assert_eq!(read(&t, &deposit).await["status"], "confirming");
    assert!(eth.vault.net().effects.is_empty());
    take_in(&t, &networks).await;
    for _ in 0..4 {
        t.run("route:eth").await;
        guardians(&t, &networks, &[0]).await;
    }
    assert_eq!(read(&t, &deposit).await["status"], "authorizing");
    assert_eq!(read(&t, &withdrawal).await["status"], "authorizing");
    assert!(t.chains.state().route_credits.is_empty());
    assert_eq!(eth.vault.net().effects, ["sweep 500000"]);
    settle(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["status"], "completed");
    assert_eq!(read(&t, &withdrawal).await["status"], "completed");
}

#[tokio::test]
async fn two_networks_at_the_same_time() {
    let Some((t, networks)) = start_routes("route_two", &["eth", "sol"]).await else {
        return;
    };
    let mut transfers = Vec::new();
    for network in &networks {
        let deposit = network.deposit(&t, network.asset(), ACCOUNT, UNITS).await;
        network.vault.pay(address(&deposit), UNITS);
        let out = format!("out-{}", network.asset());
        let withdrawal = network.withdrawal(&t, &out, 200_000).await;
        burn(&t, network, &withdrawal, 200_000).await;
        transfers.extend([deposit, withdrawal]);
    }
    work::seed(&t.app).await.expect("jobs");
    for _ in 0..40 {
        tokio::join!(
            async { while work::step(&t.app).await.expect("a queue") {} },
            async { while work::step(&t.app).await.expect("a queue") {} },
        );
        guardians(&t, &networks, &[0, 1]).await;
        for network in &networks {
            network.vault.finalize();
        }
        sqlx::query("UPDATE jobs SET run_at = now()")
            .execute(&t.app.db)
            .await
            .expect("due");
    }
    for transfer in &transfers {
        let done = read(&t, transfer).await;
        assert_eq!(done["status"], "completed", "{done}");
    }
    for network in &networks {
        assert_eq!(
            network.vault.net().effects,
            ["sweep 500000", "release 199000"]
        );
    }
}

#[tokio::test]
async fn between_two_readings_nothing_looks_short() {
    let Some((t, networks)) = start_routes("route_books", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    // The first entry is that of Bitcoin.
    for job in ["scan", "snapshot", "watch"] {
        t.run(job).await;
    }
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    // One step after the other, and a look at the books after each.
    for _ in 0..6 {
        t.run(&eth.kind()).await;
        assert_eq!(reserve(&t).await["status"], "covered");
        eth.vault.finalize();
        guardians(&t, &networks, &[0, 1]).await;
        assert_eq!(reserve(&t).await["status"], "covered");
    }
    let books = reserve(&t).await;
    assert_eq!(books["locked"]["amount"], eth.external(UNITS), "{books}");
    assert_eq!(books["issued"]["amount"]["units"], UNITS.to_string());
    // Each side with the block of its own network.
    assert_eq!(books["locked"]["height"], 100);
    assert_eq!(books["issued"]["height"], LEDGER);

    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    for _ in 0..6 {
        t.run(&eth.kind()).await;
        assert_eq!(reserve(&t).await["status"], "covered");
        // The coins leave after the last pass, which still lists them as on their way.
        eth.vault.finalize();
        guardians(&t, &networks, &[0, 1]).await;
    }
    assert_eq!(read(&t, &withdrawal).await["status"], "completed");
    let books = reserve(&t).await;
    assert_eq!(books["locked"]["amount"], eth.external(UNITS - 199_000));

    // Coins that are really gone are not hidden.
    eth.vault.net().steal(1);
    t.run(&eth.kind()).await;
    assert_eq!(reserve(&t).await["status"], "short");
}

#[tokio::test]
async fn no_withdrawal_to_an_address_that_takes_no_coins() {
    let Some((t, networks)) = start_routes("routes_closed_recipient", &["eth"]).await else {
        return;
    };
    let network = &networks[0];
    network.vault.net().closed.insert([5; 32]);
    let body = json!({
        "asset": network.asset(), "source_chain": "stellar:testnet",
        "destination_chain": network.route.deployment.chain,
        "amount": { "units": "1000000", "decimals": 7 },
        "recipient": format!("0x{}", hex::encode([5; 32])), "sender": common::ACCOUNT,
    });
    let (status, problem) = t
        .request("POST", "/v1/transfers", Some(body), Some("closed"))
        .await;
    assert_eq!(
        (status.as_u16(), &problem["code"]),
        (422, &json!("recipient_cannot_receive"))
    );
    assert_eq!(count(&t, "SELECT count(*) FROM transfers").await, 0);
}

async fn due(t: &common::Test, kind: String) -> bool {
    sqlx::query_scalar("SELECT run_at <= now() FROM jobs WHERE kind = $1")
        .bind(kind)
        .fetch_one(&t.app.db)
        .await
        .expect("a job")
}

#[tokio::test]
async fn the_signature_that_completes_both_groups_wakes_the_route() {
    let Some((t, networks)) = start_routes("route_wake", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    take_in(&t, &networks).await;
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    t.run("route:eth").await;
    work::seed(&t.app).await.expect("jobs");

    let work = t.get("/relay/v1/work").await.1;
    let credit = &work["credits"][0];
    let release = work["releases"][0]["id"].as_str().expect("a release");
    let mut attestations = Vec::new();
    // Two of each group are enough if theirs end at the same time. One more wakes it once more.
    for (group, n, end) in [
        (0, 1, 2),
        (0, 2, 1),
        (1, 11, 2),
        (1, 12, 2),
        (0, 2, 2),
        (0, 3, 2),
    ] {
        let end = common::expiry(end);
        attestations.push(eth.attestation_until(credit, group, n, end).await);
    }
    let mut signatures = Vec::new();
    for n in [1, 2, 11, 12, 3] {
        signatures.push(eth.signature(&t, release, n).await);
    }
    for (path, bodies, enough) in [
        ("/relay/v1/route-attestations", attestations, 4..),
        ("/relay/v1/route-signatures", signatures, 3..),
    ] {
        for (i, body) in bodies.into_iter().enumerate() {
            sqlx::query("UPDATE jobs SET run_at = now() + interval '10 seconds'")
                .execute(&t.app.db)
                .await
                .expect("later");
            // The same one again is no news.
            for body in [body.clone(), body] {
                let (status, problem) = t.request("POST", path, Some(body), None).await;
                assert_eq!(status, 204, "{problem}");
            }
            let woken = due(&t, eth.kind()).await;
            assert_eq!(woken, enough.contains(&i), "{path}, number {i}");
        }
    }
}

/// Two routes with one credit each, and the first is sent while the second waits for the account.
async fn two_credits_waiting(
    name: &str,
) -> Option<(common::Test, Vec<routes::Network>, Vec<Value>)> {
    let (t, networks) = start_routes(name, &["eth", "sol"]).await?;
    let mut deposits = Vec::new();
    for network in &networks {
        let deposit = network.deposit(&t, network.asset(), ACCOUNT, UNITS).await;
        network.vault.pay(address(&deposit), UNITS);
        take_in(&t, &networks).await;
        deposits.push(deposit);
    }
    guardians(&t, &networks, &[0, 1]).await;
    t.chains.state().hold = true;
    t.run("route:eth").await;
    Some((t, networks, deposits))
}

#[tokio::test]
async fn a_route_sends_in_the_pass_that_finds_the_account_free() {
    let Some((t, _networks, deposits)) = two_credits_waiting("route_turn").await else {
        return;
    };
    t.run("route:sol").await;
    assert!(t.chains.state().route_credits.is_empty());
    t.chains.state().hold = false;
    t.run("route:sol").await;
    assert_eq!(t.chains.state().route_credits.len(), 2);
    assert_eq!(read(&t, &deposits[1]).await["status"], "completed");
}

#[tokio::test]
async fn an_applied_credit_needs_no_answer_from_the_gateway() {
    let Some((t, _networks, deposits)) = two_credits_waiting("route_applied").await else {
        return;
    };
    t.chains.state().hold = false;
    t.run("sent").await;
    // A server that has not seen the ledger yet.
    t.chains.state().minted.clear();
    t.run("route:eth").await;
    assert_eq!(read(&t, &deposits[0]).await["status"], "completed");
    assert_eq!(t.chains.state().route_credits.len(), 1);
}

/// The numbers of deposits start again with each vault, and a database can have seen an earlier one.
#[tokio::test]
async fn a_credit_of_an_earlier_gateway_is_not_taken_for_a_new_one() {
    let Some((t, _networks, deposits)) = two_credits_waiting("route_earlier").await else {
        return;
    };
    sqlx::query(
        "INSERT INTO chain_txs (tx_hash, account, purpose, envelope, built_at, valid_until, state) \
         SELECT '\\x07', 'G', 'route-credit:eth:' || encode(id, 'hex'), '', 0, 0, 'applied' \
         FROM route_deposits WHERE asset = 'eth'",
    )
    .execute(&t.app.db)
    .await
    .expect("an earlier transaction");
    t.run("route:eth").await;
    assert_ne!(read(&t, &deposits[0]).await["status"], "completed");
}

#[tokio::test]
async fn a_database_stays_with_its_gateway() {
    let Some((t, _networks)) = start_routes("route_gateway", &["eth"]).await else {
        return;
    };
    for _ in 0..2 {
        same_gateways(&t.app).await.expect("the same gateway");
    }
    sqlx::query("UPDATE cursors SET value = 'C' WHERE name = 'gateway:eth'")
        .execute(&t.app.db)
        .await
        .expect("another gateway");
    let error = same_gateways(&t.app).await.expect_err("not the same");
    assert!(error.to_string().contains("new database"), "{error}");
}
