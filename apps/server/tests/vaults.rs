//! What the vaults whose guardians change ask of the server: sweeps by both groups, coins that go back to their
//! depositor, memos, fees that can change, new sets of guardians and their signs of life.

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/routes.rs"]
mod routes;

use common::{ACCOUNT, Test};
use routes::{
    MAXIMUM, Network, REFUND, address, burn, groups, guardians, order_expiry, read, settle,
    start_routes, sweeps, take_in,
};
use serde_json::{Value, json};
use toketoke_server::routes::{FeePlan, Least};

const UNITS: u64 = 500_000;

async fn count(t: &Test, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&t.app.db)
        .await
        .expect("a count")
}

async fn execute(t: &Test, query: &'static str) {
    sqlx::query(query).execute(&t.app.db).await.expect("done");
}

async fn post(t: &Test, path: &str, body: Value) -> u16 {
    t.request("POST", path, Some(body), None).await.0.as_u16()
}

async fn asked(t: &Test) -> Value {
    t.get("/relay/v1/work").await.1
}

fn body(network: &Network, to: &str) -> Value {
    json!({
        "asset": network.asset(), "source_chain": network.route.deployment.chain,
        "destination_chain": "stellar:testnet", "amount": network.external(UNITS), "recipient": to,
        "refund_address": format!("0x{}", hex::encode(REFUND)),
    })
}

/// Long enough ago that no sweep by somebody else can still show up.
async fn patience_ends(t: &Test) {
    execute(
        t,
        "UPDATE route_addresses SET gone_at = gone_at - interval '2 hours'",
    )
    .await;
}

#[tokio::test]
async fn coins_that_were_not_swept_go_back_to_their_depositor() {
    let Some((t, networks)) = start_routes("vault_refund", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let mut without = body(eth, ACCOUNT);
    without["refund_address"] = Value::Null;
    let (status, problem) = t
        .request("POST", "/v1/transfers", Some(without), Some("none"))
        .await;
    assert_eq!(
        (status.as_u16(), &problem["errors"][0]["pointer"]),
        (422, &json!("/refund_address")),
        "{problem}"
    );

    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    let derivation = &deposit["next_action"]["deposit_address"]["derivation"];
    assert_eq!(derivation["refund"], hex::encode(REFUND));
    assert_eq!(derivation["memo"], Value::Null);
    assert_eq!(derivation["inner"].as_str().map(str::len), Some(64));
    assert_eq!(
        deposit["next_action"]["deposit_address"]["refund_address"],
        format!("0x{}", hex::encode(REFUND))
    );
    assert_eq!(deposit["refund"]["inner"], derivation["inner"], "{deposit}");
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    let waits = read(&t, &deposit).await;
    assert_eq!(waits["status"], "confirming");
    assert!(!waits["refund"].is_null(), "{waits}");

    assert_eq!(eth.vault.take_back(address(&deposit)), UNITS);
    t.run("route:eth").await;
    assert_eq!(
        read(&t, &deposit).await["status"],
        "confirming",
        "somebody may have swept it, and that is not final yet"
    );
    patience_ends(&t).await;
    t.run("route:eth").await;
    let gone = read(&t, &deposit).await;
    assert_eq!(
        (&gone["status"], &gone["final"]),
        (&json!("refunded"), &json!(true)),
        "{gone}"
    );
    assert_eq!(count(&t, "SELECT count(*) FROM route_txs").await, 0);
    assert_eq!(asked(&t).await["sweeps"], json!([]));
}

#[tokio::test]
async fn a_sweep_that_loses_the_race_with_a_refund_is_not_sent_for_ever() {
    let Some((t, networks)) = start_routes("vault_race", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    sweeps(&t, &networks, &[0, 1]).await;
    eth.vault.net().slow = true;
    t.run("route:eth").await;
    eth.vault.take_back(address(&deposit));
    for _ in 0..3 {
        t.run("route:eth").await;
        execute(
            &t,
            "UPDATE route_txs SET created_at = created_at - interval '2 days'",
        )
        .await;
        patience_ends(&t).await;
    }
    assert_eq!(count(&t, "SELECT count(*) FROM route_txs").await, 1);
    assert_eq!(
        count(&t, "SELECT count(*) FROM route_txs WHERE state = 'failed'").await,
        1
    );
    assert_eq!(read(&t, &deposit).await["status"], "refunded");
}

#[tokio::test]
async fn a_sweep_needs_current_signatures_of_both_groups() {
    let Some((t, networks)) = start_routes("vault_sweeps", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS / 100);
    t.run("route:eth").await;
    assert_eq!(asked(&t).await["sweeps"], json!([]), "below the minimum");
    let below = read(&t, &deposit).await;
    assert_eq!(below["reason"], "below_minimum", "{below}");
    assert!(!below["refund"].is_null());
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    let work = asked(&t).await;
    let sweep = &work["sweeps"][0];
    assert_eq!(sweep["terms"]["to"], ACCOUNT, "{work}");

    let path = "/relay/v1/route-sweeps";
    let good = eth.sweep(sweep, 1, order_expiry());
    for (field, value, status) in [
        ("signature", json!("00".repeat(65)), 403),
        (
            "guardian",
            eth.sweep(sweep, 2, order_expiry())["guardian"].clone(),
            403,
        ),
        ("expiry", json!(order_expiry() + 1), 422),
        ("expiry", json!(order_expiry() + 86_400), 422),
        ("guardian_set", json!(2), 422),
        ("commit", json!("11".repeat(32)), 422),
    ] {
        let mut wrong = good.clone();
        wrong[field] = value;
        assert_eq!(post(&t, path, wrong).await, status, "{field}");
    }
    assert_eq!(
        post(&t, path, eth.sweep(sweep, 99, order_expiry())).await,
        403
    );
    assert_eq!(count(&t, "SELECT count(*) FROM route_sweeps").await, 0);

    // One group is not enough, and neither are two that end at different times.
    for (n, expiry) in [
        (1, order_expiry()),
        (2, order_expiry()),
        (11, order_expiry() - 1_800),
        (12, order_expiry() - 1_800),
    ] {
        assert_eq!(post(&t, path, eth.sweep(sweep, n, expiry)).await, 204);
    }
    t.run("route:eth").await;
    assert!(eth.vault.net().effects.is_empty());
    assert_eq!(asked(&t).await["sweeps"][0]["commit"], sweep["commit"]);

    // Signatures that end before a transaction could be in a block are thrown away, and it is asked again.
    for n in [11, 12] {
        assert_eq!(
            post(&t, path, eth.sweep(sweep, n, order_expiry())).await,
            204
        );
    }
    assert_eq!(asked(&t).await["sweeps"], json!([]));
    execute(&t, "UPDATE route_sweeps SET expiry = expiry - 86400").await;
    t.run("route:eth").await;
    assert!(eth.vault.net().effects.is_empty());
    assert_eq!(count(&t, "SELECT count(*) FROM route_sweeps").await, 0);
    assert_eq!(asked(&t).await["sweeps"][0]["commit"], sweep["commit"]);
    sweeps(&t, &networks, &[0, 1]).await;
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["sweep 505000"]);
}

#[tokio::test]
async fn coins_that_come_after_the_sweep_have_their_own_sweep() {
    let Some((t, networks)) = start_routes("vault_more", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    take_in(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["refund"], Value::Null);
    eth.vault.pay(address(&deposit), UNITS);
    // The signatures of the first sweep name the address and not an amount, so they serve until they expire.
    t.run("route:eth").await;
    assert_eq!(asked(&t).await["sweeps"], json!([]));
    assert_eq!(eth.vault.net().effects, ["sweep 500000", "sweep 500000"]);
    settle(&t, &networks).await;
    assert_eq!(eth.vault.net().effects, ["sweep 500000", "sweep 500000"]);
    assert_eq!(
        count(
            &t,
            "SELECT count(*) FROM transfers WHERE status = 'completed'"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn no_sweep_for_a_recipient_who_cannot_be_credited() {
    let Some((t, networks)) = start_routes("vault_held", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    sweeps(&t, &networks, &[0, 1]).await;
    // The trustline goes after the guardians signed: the coins stay where they can be taken back.
    t.chains.state().trustless.insert(ACCOUNT.into());
    t.run("route:eth").await;
    assert!(eth.vault.net().effects.is_empty());
    let held = read(&t, &deposit).await;
    assert_eq!(held["reason"], "trustline_missing", "{held}");
    assert!(!held["refund"].is_null());
    assert_eq!(asked(&t).await["sweeps"], json!([]));
    t.chains.state().trustless.clear();
    t.run("route:eth").await;
    eth.vault.finalize();
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["sweep 500000"]);

    // It goes after the attestations were signed: nothing is sent to the gateway.
    guardians(&t, &networks, &[0, 1]).await;
    t.chains.state().trustless.insert(ACCOUNT.into());
    t.run("route:eth").await;
    assert!(t.chains.state().route_credits.is_empty());
    assert_eq!(read(&t, &deposit).await["status"], "action_required");
    t.chains.state().trustless.clear();
    settle(&t, &networks).await;
    assert_eq!(read(&t, &deposit).await["status"], "completed");
}

/// The vault would take it in parts, and the last ones might never be credited.
#[tokio::test]
async fn no_sweep_of_more_than_can_ever_be_issued() {
    let Some((t, networks)) = start_routes("vault_ceiling", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, MAXIMUM).await;
    eth.vault.pay(address(&deposit), 2 * MAXIMUM);
    t.chains.state().room = Some(2 * MAXIMUM - 1);
    t.run("route:eth").await;
    assert_eq!(read(&t, &deposit).await["reason"], "limit_reached");
    assert_eq!(asked(&t).await["sweeps"], json!([]));
    t.chains.state().room = Some(2 * MAXIMUM);
    t.run("route:eth").await;
    assert_eq!(asked(&t).await["sweeps"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn a_new_set_of_guardians_signs_again() {
    let Some((t, networks)) = start_routes("vault_rotate", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let deposit = eth.deposit(&t, "in", ACCOUNT, UNITS).await;
    eth.vault.pay(address(&deposit), UNITS);
    t.run("route:eth").await;
    sweeps(&t, &networks, &[0, 1]).await;
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    burn(&t, eth, &withdrawal, 200_000).await;
    t.run("route:eth").await;
    let work = asked(&t).await;
    let id = work["releases"][0]["id"]
        .as_str()
        .expect("a release")
        .to_owned();
    let mut old = Vec::new();
    for n in [1, 2, 11, 12] {
        old.push(eth.signature(&t, &id, n).await);
    }
    for signature in &old {
        assert_eq!(
            post(&t, "/relay/v1/route-signatures", signature.clone()).await,
            204
        );
    }
    assert_eq!(asked(&t).await["releases"], json!([]));

    // The same keys under another number: what was signed before is worth nothing.
    let paid = eth.vault.net().effects.len();
    eth.vault
        .net()
        .rotate(groups(&routes::OPERATORS, &routes::COSIGNERS));
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects.len(), paid);
    assert_eq!(asked(&t).await["releases"][0]["id"], id.as_str());
    assert_eq!(
        post(&t, "/relay/v1/route-signatures", old[0].clone()).await,
        422
    );
    settle(&t, &networks).await;
    assert_eq!(read(&t, &withdrawal).await["status"], "completed");
    let status = t.get("/v1/status").await.1;
    assert_eq!(
        status["vaults"],
        json!([{ "asset": "eth", "set": 2, "pending": null }])
    );
}

#[tokio::test]
async fn a_sign_of_life_is_sent_when_both_groups_signed_one() {
    let Some((t, networks)) = start_routes("vault_life", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let path = "/relay/v1/route-lives";
    let mut wrong = eth.life(1, order_expiry());
    wrong["signature"] = eth.life(2, order_expiry())["signature"].clone();
    assert_eq!(post(&t, path, wrong).await, 403);
    for n in [1, 2] {
        assert_eq!(post(&t, path, eth.life(n, order_expiry())).await, 204);
    }
    eth.vault.net().active -= 2 * 86_400;
    t.run("route:eth").await;
    assert!(eth.vault.net().effects.is_empty(), "one group is not both");
    for n in [11, 12] {
        assert_eq!(post(&t, path, eth.life(n, order_expiry())).await, 204);
    }
    // A change of keys that waits for its signatures is not replaced.
    let change = toketoke_chains::vault::Pending {
        groups: groups(&[4, 5, 6], &[13, 14]),
        since: eth.vault.net().active,
        recovery: false,
    };
    eth.vault.net().pending = Some(change.clone());
    t.run("route:eth").await;
    assert!(eth.vault.net().effects.is_empty());
    let status = t.get("/v1/status").await.1;
    assert_eq!(
        status["vaults"][0]["pending"]["kind"], "guardians",
        "{status}"
    );
    assert!(status["vaults"][0]["pending"]["ready_at"].is_string());
    eth.vault.net().pending = None;
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["propose"]);
    // The vault just saw them, so the same signatures are not sent again.
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["propose"]);
    assert_eq!(
        t.get("/v1/status").await.1["vaults"][0]["pending"],
        Value::Null
    );
    // Recovery holders who started something are answered at once.
    let since = eth.vault.net().active;
    eth.vault.net().pending = Some(toketoke_chains::vault::Pending {
        recovery: true,
        since,
        ..change
    });
    execute(
        &t,
        "UPDATE route_txs SET created_at = created_at - interval '1 day'",
    )
    .await;
    t.run("route:eth").await;
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["propose", "propose"]);
}

#[tokio::test]
async fn a_short_quiet_time_brings_the_sign_of_life_forward() {
    let Some((t, networks)) = start_routes("vault_short_quiet", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    for n in [1, 2, 11, 12] {
        let body = eth.life(n, order_expiry());
        assert_eq!(post(&t, "/relay/v1/route-lives", body).await, 204);
    }
    {
        // The recovery holders may act after an hour, long before a day has passed.
        let mut net = eth.vault.net();
        net.quiet = 3_600;
        net.active -= 1_800;
    }
    t.run("route:eth").await;
    assert_eq!(eth.vault.net().effects, ["propose"]);
}

#[tokio::test]
async fn a_memo_is_part_of_the_address_and_of_what_is_attested() {
    let Some((t, networks)) = start_routes("vault_memo", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let memo = u64::MAX - 1;
    let muxed =
        stellar_strkey::Strkey::MuxedAccountEd25519(stellar_strkey::ed25519::MuxedAccount {
            ed25519: stellar_strkey::ed25519::PublicKey::from_string(ACCOUNT)
                .expect("a key")
                .0,
            id: memo,
        })
        .to_string();
    let contract = stellar_strkey::Contract([1; 32]).to_string();
    for (key, to, given) in [
        ("sign", ACCOUNT, json!("+5")),
        ("zero", ACCOUNT, json!("05")),
        ("space", ACCOUNT, json!(" 5")),
        ("empty", ACCOUNT, json!("")),
        ("big", ACCOUNT, json!("18446744073709551616")),
        ("number", ACCOUNT, json!(5)),
        ("twice", muxed.as_str(), json!("5")),
        ("contract", contract.as_str(), json!("5")),
    ] {
        let mut wrong = body(eth, to);
        wrong["memo"] = given;
        let (status, problem) = t
            .request("POST", "/v1/transfers", Some(wrong), Some(key))
            .await;
        assert!(status.is_client_error(), "{key}: {problem}");
    }
    assert_eq!(count(&t, "SELECT count(*) FROM transfers").await, 0);

    let mut plain = body(eth, ACCOUNT);
    plain["memo"] = json!(memo.to_string());
    let (_, first) = t
        .request("POST", "/v1/transfers", Some(plain), Some("memo"))
        .await;
    let (_, second) = t
        .request(
            "POST",
            "/v1/transfers",
            Some(body(eth, &muxed)),
            Some("muxed"),
        )
        .await;
    for deposit in [&first, &second] {
        let derivation = &deposit["next_action"]["deposit_address"]["derivation"];
        assert_eq!(derivation["memo"], memo.to_string(), "{deposit}");
        assert_eq!(deposit["recipient"], ACCOUNT);
    }
    eth.vault.pay(address(&second), UNITS);
    t.run("route:eth").await;
    assert_eq!(
        asked(&t).await["sweeps"][0]["terms"]["memo"],
        memo.to_string()
    );
    // The helpers check that the commit follows from the terms, and attest with their memo.
    settle(&t, &networks).await;
    assert_eq!(read(&t, &second).await["status"], "completed");
    let credits = t.chains.state().route_credits.clone();
    assert!(
        matches!(&credits[0], toketoke_server::chain::Call::RouteCredit { memo: Some(m), .. } if *m == memo),
        "{credits:?}"
    );
}

#[tokio::test]
async fn a_fee_that_rises_soon_is_the_one_that_is_told() {
    let Some((t, networks)) = start_routes("vault_fees", &["eth"]).await else {
        return;
    };
    let eth = &networks[0];
    let from =
        u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).expect("a time") + 3_600;
    t.chains.state().route_fees = Some(FeePlan {
        current: Least {
            min_in: 1_000,
            min_out: 2_000,
        },
        next: Least {
            min_in: 3_000,
            min_out: 4_000,
        },
        from,
    });
    t.run("route:eth").await;
    let routes = t.get("/v1/routes?asset=eth").await.1;
    assert_eq!(
        routes["data"][0]["fee"]["minimum"]["units"], "1000",
        "{routes}"
    );
    assert_eq!(routes["data"][0]["fee"]["next"]["minimum"]["units"], "3000");
    assert!(routes["data"][1]["fee"]["next"]["from"].is_string());
    assert_eq!(routes["data"][1]["fee"]["minimum"], eth.external(2_000));
    assert_eq!(routes["data"][1]["fee"]["basis_points"], 10);
    let quote = t
        .request(
            "POST",
            "/v1/quotes",
            Some(json!({ "asset": "eth", "source_chain": "stellar:testnet",
                "destination_chain": eth.route.deployment.chain,
                "amount": { "units": "200000", "decimals": 7 } })),
            None,
        )
        .await
        .1;
    assert_eq!(
        quote["max_fee"],
        json!({ "units": "4000", "decimals": 7 }),
        "{quote}"
    );
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    let arguments = &withdrawal["next_action"]["arguments"];
    assert_eq!(arguments[4]["name"], "max_fee", "{withdrawal}");
    let max = toketoke_chains::scval::i128(4_000);
    let max = stellar_xdr::WriteXdr::to_xdr_base64(&max, stellar_xdr::Limits::none()).expect("xdr");
    assert_eq!(arguments[4]["value"], max);
}

/// The rows of earlier deployments stay, and nothing is done with them any more.
#[tokio::test]
async fn the_migration_retires_what_earlier_deployments_left() {
    let Ok(base) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    let (server, _) = base.rsplit_once('/').expect("a database");
    let name = format!("test_vault_migration_{}", std::process::id());
    let admin = sqlx::PgPool::connect(&base).await.expect("the server");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("a database");
    let db = sqlx::PgPool::connect(&format!("{server}/{name}"))
        .await
        .expect("connected");
    let run = async |sql: &'static str| {
        sqlx::raw_sql(sql).execute(&db).await.expect("sql");
    };
    run(include_str!("../migrations/0001_init.sql")).await;
    run(include_str!("../migrations/0002_routes.sql")).await;
    run(include_str!("../migrations/0003_woken.sql")).await;
    run(include_str!("../migrations/0004_webhooks.sql")).await;
    run("INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, source_chain_name, asset) VALUES \
         ('00000000-0000-0000-0000-000000000001', 1, 'a', '', 'deposit', 'awaiting_funds', 1, 0, 'G', 'eth', 'eth'), \
         ('00000000-0000-0000-0000-000000000002', 1, 'b', '', 'deposit', 'authorizing', 1, 0, 'G', 'eth', 'eth'); \
         INSERT INTO route_addresses (asset, commit, address, recipient, salt) VALUES ('eth', '\\x01', 'a', 'G', 1); \
         INSERT INTO route_deposits (asset, id, commit, units, tx, transfer_id) VALUES \
         ('eth', '\\x02', '\\x01', 1, '', '00000000-0000-0000-0000-000000000002')").await;
    // What was seen on the chains without a request: a deposit with the number 2, and a withdrawal.
    let seen = "INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, source_chain_name, asset, withdrawal_id, route_commit) VALUES \
         (gen_random_uuid(), 0, 'eth:02', '', 'deposit', 'completed', 1, 0, 'G', 'eth', 'eth', NULL, '\\x01'), \
         (gen_random_uuid(), 0, 'stellar:eth:03', '', 'withdrawal', 'completed', 1, 0, 'G', 'stellar', 'eth', '\\x03', NULL); \
         INSERT INTO route_withdrawals (asset, id, recipient, units, transfer_id) \
         SELECT 'eth', withdrawal_id, '\\x05', 1, id FROM transfers WHERE withdrawal_id = '\\x03'; \
         INSERT INTO route_txs (asset, tx, purpose, envelope) VALUES ('eth', 't', 'release:03', ''); \
         INSERT INTO route_signatures (asset, id, guardian, signature) VALUES ('eth', '\\x03', '', ''); \
         INSERT INTO route_attestations (asset, id, cosigner, guardian_set, expiry, key, signature) \
         VALUES ('eth', '\\x02', false, 1, 1, '', '')";
    run(seen).await;
    run(include_str!(
        "../migrations/0005_vaults_with_a_way_back.sql"
    ))
    .await;
    let states: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT status, reason FROM transfers WHERE client_id = 1 ORDER BY id")
            .fetch_all(&db)
            .await
            .expect("transfers");
    let expected = [
        ("expired".to_owned(), None),
        ("on_hold".to_owned(), Some("deployment_retired".to_owned())),
    ];
    assert_eq!(states, expected);
    let kept: (i64, String) = sqlx::query_as("SELECT count(*), max(state) FROM route_deposits")
        .fetch_one(&db)
        .await
        .expect("a deposit");
    assert_eq!(kept, (1, "retired".to_owned()));
    // New vaults count from the start again. The same numbers and ids are free for them.
    run("INSERT INTO route_addresses (asset, commit, address, recipient, salt) VALUES ('eth', '\\x01', 'b', 'G', 1); \
         INSERT INTO route_deposits (asset, id, commit, units, tx, transfer_id) VALUES \
         ('eth', '\\x02', '\\x01', 1, '', '00000000-0000-0000-0000-000000000002')").await;
    run(seen).await;
    let shown: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT address FROM route_addresses WHERE asset = 'retired:eth' UNION ALL \
         SELECT route_address FROM ({} WHERE t.idempotency_key = 'retired:eth:02') AS old",
        toketoke_server::model::SELECT
    )))
    .fetch_all(&db)
    .await
    .expect("the address of an old transfer");
    assert_eq!(shown[0], "a");
}
