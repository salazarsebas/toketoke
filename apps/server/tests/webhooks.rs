//! Webhooks against a real database: what is sent, and that nothing is lost when the server dies.

#[allow(dead_code)]
mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::StatusCode;
use common::{ACCOUNT, REFUND, Test, start};
use serde_json::{Value, json};
use toketoke_server::database;
use toketoke_server::webhooks::{self, Post, sign};
use toketoke_server::work::state;

type Sent = ([(&'static str, String); 3], Vec<u8>);

/// A receiver: what it was sent, and how it answers.
#[derive(Default)]
struct Receiver {
    got: Mutex<Vec<Sent>>,
    down: bool,
    /// Never answers, like a server that is killed while it waits.
    stuck: bool,
}

#[async_trait]
impl Post for Receiver {
    async fn post(
        &self,
        url: &str,
        headers: [(&'static str, String); 3],
        body: Vec<u8>,
    ) -> Result<(), String> {
        assert_eq!(url, "https://hooks.example.com/t");
        self.got.lock().expect("lock").push((headers, body));
        if self.stuck {
            std::future::pending::<()>().await;
        }
        if self.down {
            Err("HTTP 500".into())
        } else {
            Ok(())
        }
    }
}

impl Receiver {
    fn got(&self) -> Vec<([(&'static str, String); 3], Value)> {
        self.got
            .lock()
            .expect("lock")
            .iter()
            .map(|(h, b)| (h.clone(), serde_json::from_slice(b).expect("json")))
            .collect()
    }
}

async fn drain(t: &Test, receiver: &Arc<Receiver>) {
    let post: Arc<dyn Post> = receiver.clone();
    webhooks::drain(&t.app, &post).await.expect("the database");
}

async fn create(t: &Test, key: &str, url: &str) -> (StatusCode, Value) {
    let body = json!({
        "asset": "btc",
        "source_chain": "bip122:00000008819873e925422c1ff0f99f7c",
        "destination_chain": "stellar:testnet",
        "amount": { "units": "150000", "decimals": 8 },
        "recipient": ACCOUNT,
        "refund_address": REFUND,
        "webhook_url": url,
    });
    t.request("POST", "/v1/transfers", Some(body), Some(key))
        .await
}

/// A deposit with a webhook whose coins have arrived: one change of status.
async fn paid(t: &Test) -> Value {
    t.run("scan").await;
    t.run("snapshot").await;
    let (status, transfer) = create(t, "k", "https://hooks.example.com/t").await;
    assert_eq!(status, 201, "{transfer}");
    let address = &transfer["next_action"]["deposit_address"]["address"];
    t.chains.pay(address.as_str().expect("an address"), 150_000);
    t.run("scan").await;
    t.run("watch").await;
    transfer
}

async fn count(t: &Test, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(&t.app.db)
        .await
        .expect("a count")
}

const WAITING: &str = "SELECT count(*) FROM webhook_deliveries";

async fn due_now(t: &Test) {
    sqlx::query("UPDATE webhook_deliveries SET next_at = now() WHERE next_at IS NOT NULL")
        .execute(&t.app.db)
        .await
        .expect("the database");
}

#[tokio::test]
async fn one_signed_post_for_each_change_of_status() {
    let Some(t) = start("hooks_signed").await else {
        return;
    };
    let created = paid(&t).await;
    let secret = created["webhook_secret"].as_str().expect("a secret");
    let id = created["id"].as_str().expect("an id");
    let receiver = Arc::new(Receiver::default());
    drain(&t, &receiver).await;
    let got = receiver.got();
    assert_eq!(got.len(), 1, "one change, and the creation is none");
    let (headers, body) = &got[0];
    let (_, shown) = t.get(&format!("/v1/transfers/{id}")).await;
    assert_eq!(body["id"], created["id"]);
    assert_eq!(body["status"], "confirming");
    assert_eq!(body["version"], shown["version"]);
    assert_eq!(body["amounts"], shown["amounts"]);
    assert_eq!(headers[0].1, format!("{id}-{}", body["version"]));
    use base64::Engine;
    let key = base64::engine::general_purpose::STANDARD
        .decode(secret.strip_prefix("whsec_").expect("a prefix"))
        .expect("base64");
    let sent = receiver.got.lock().expect("lock")[0].1.clone();
    let timestamp = headers[1].1.parse().expect("seconds");
    assert_eq!(headers[2].1, sign(&key, &headers[0].1, timestamp, &sent));
    drain(&t, &receiver).await;
    assert_eq!(receiver.got().len(), 1);
    assert_eq!(count(&t, WAITING).await, 0);
}

#[tokio::test]
async fn neither_the_url_nor_the_secret_is_shown_again() {
    let Some(t) = start("hooks_secret").await else {
        return;
    };
    let created = paid(&t).await;
    let secret = created["webhook_secret"].as_str().expect("a secret");
    let id = created["id"].as_str().expect("an id");
    let (status, again) = create(&t, "k", "https://hooks.example.com/t").await;
    assert_eq!(status, 200);
    let (_, one) = t.get(&format!("/v1/transfers/{id}")).await;
    let (_, all) = t.get("/v1/transfers").await;
    for shown in [again, one, all] {
        let text = shown.to_string();
        assert!(
            !text.contains(secret) && !text.contains("hooks.example.com"),
            "{text}"
        );
        assert!(!text.contains("webhook"), "{text}");
    }
    // Another address is another request.
    let (status, problem) = create(&t, "k", "https://hooks.example.com/other").await;
    assert_eq!(status, 422, "{problem}");
}

#[tokio::test]
async fn an_address_we_never_call_creates_nothing() {
    let Some(t) = start("hooks_refused").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    for url in [
        "http://hooks.example.com/",
        "https://10.0.0.1/",
        "https://[::1]/",
    ] {
        let (status, problem) = create(&t, url, url).await;
        assert_eq!(status, 422, "{url}: {problem}");
        assert_eq!(problem["code"], "invalid_webhook_url");
    }
    assert_eq!(count(&t, "SELECT count(*) FROM transfers").await, 0);
}

#[tokio::test]
async fn a_change_and_its_delivery_are_stored_together() {
    let Some(t) = start("hooks_atomic").await else {
        return;
    };
    paid(&t).await;
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM transfers")
        .fetch_one(&t.app.db)
        .await
        .expect("a transfer");
    let change = |status| state::Change {
        status,
        detail: "",
        ..state::Change::default()
    };
    // Killed before the commit: neither.
    let mut tx = t.app.db.begin().await.expect("a transaction");
    state::apply(&mut tx, id, change("authorizing"))
        .await
        .expect("applied");
    drop(tx);
    assert_eq!(count(&t, WAITING).await, 1);
    // A change of the reason alone is no change of status.
    for (status, reason, waiting) in [
        ("on_hold", "stopped", 2),
        ("on_hold", "too_old", 2),
        ("settling", "x", 3),
    ] {
        let mut tx = t.app.db.begin().await.expect("a transaction");
        let change = state::Change {
            reason: Some(reason),
            ..change(status)
        };
        state::apply(&mut tx, id, change).await.expect("applied");
        tx.commit().await.expect("committed");
        assert_eq!(count(&t, WAITING).await, waiting, "{status} {reason}");
    }
    // Each one says what the transfer was then, not what it is now.
    let receiver = Arc::new(Receiver::default());
    drain(&t, &receiver).await;
    let mut said: Vec<String> = receiver
        .got()
        .iter()
        .map(|(_, b)| b["status"].as_str().expect("a status").to_owned())
        .collect();
    said.sort();
    assert_eq!(said, ["confirming", "on_hold", "settling"]);
}

#[tokio::test]
async fn a_server_that_dies_loses_no_delivery() {
    let Some(mut t) = start("hooks_killed").await else {
        return;
    };
    paid(&t).await;
    // Killed between the change and the delivery: another process finds the row.
    let url = {
        let name: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&t.app.db)
            .await
            .expect("a name");
        let base = std::env::var("TEST_DATABASE_URL").expect("set");
        format!("{}/{name}", base.rsplit_once('/').expect("a database").0)
    };
    t.app.db.close().await;
    t.app.db = database(&url, 8).await.expect("the same database");
    // Killed while the receiver has it and has not answered.
    let stuck = Arc::new(Receiver {
        stuck: true,
        ..Receiver::default()
    });
    let dying = tokio::spawn({
        let (app, post): (_, Arc<dyn Post>) = (t.app.clone(), stuck.clone());
        async move { webhooks::drain(&app, &post).await }
    });
    while stuck.got().is_empty() {
        tokio::task::yield_now().await;
    }
    dying.abort();
    let _ = dying.await;
    let receiver = Arc::new(Receiver::default());
    drain(&t, &receiver).await;
    assert!(receiver.got().is_empty(), "the lease still runs");
    // The lease runs out.
    due_now(&t).await;
    drain(&t, &receiver).await;
    let got = receiver.got();
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0].0[0].1,
        stuck.got()[0].0[0].1,
        "the same id, so it can be dropped"
    );
}

#[tokio::test]
async fn pauses_grow_and_end() {
    let Some(t) = start("hooks_pauses").await else {
        return;
    };
    paid(&t).await;
    let down = Arc::new(Receiver {
        down: true,
        ..Receiver::default()
    });
    let mut pauses = Vec::new();
    loop {
        drain(&t, &down).await;
        let pause: Option<f64> = sqlx::query_scalar(
            "SELECT extract(epoch FROM next_at - now())::float8 FROM webhook_deliveries",
        )
        .fetch_one(&t.app.db)
        .await
        .expect("a delivery");
        let Some(pause) = pause else { break };
        pauses.push(pause);
        due_now(&t).await;
    }
    assert_eq!(pauses.len() + 1, down.got().len());
    assert_eq!(pauses.len(), 10);
    assert!(pauses.is_sorted(), "{pauses:?}");
    let day = pauses.iter().sum::<f64>();
    assert!((72_000.0..100_000.0).contains(&day), "{day}");
    due_now(&t).await;
    drain(&t, &down).await;
    assert_eq!(down.got().len(), 11, "given up");
}

#[tokio::test]
async fn one_host_gets_only_two_at_once() {
    let Some(t) = start("hooks_per_host").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    for n in 0..4 {
        let (_, transfer) = create(&t, &format!("k{n}"), "https://hooks.example.com/t").await;
        let address = &transfer["next_action"]["deposit_address"]["address"];
        t.chains.pay(address.as_str().expect("an address"), 150_000);
    }
    t.run("scan").await;
    t.run("watch").await;
    assert_eq!(count(&t, WAITING).await, 4);
    let stuck = Arc::new(Receiver {
        stuck: true,
        ..Receiver::default()
    });
    let waiting = tokio::spawn({
        let (app, post): (_, Arc<dyn Post>) = (t.app.clone(), stuck.clone());
        async move { webhooks::drain(&app, &post).await }
    });
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(stuck.got().len(), 2);
    waiting.abort();
}

#[tokio::test]
async fn the_creation_and_the_post_match_the_openapi_file() {
    let Some(t) = start("hooks_openapi").await else {
        return;
    };
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api/openapi.yaml");
    let document: Value =
        serde_yaml_ng::from_str(&std::fs::read_to_string(path).expect("the openapi file"))
            .expect("yaml");
    let conforms = |name: &str, value: &Value| {
        let mut schema = json!({ "$ref": format!("#/components/schemas/{name}") });
        schema["components"] = document["components"].clone();
        let validator = jsonschema::validator_for(&schema).expect("a schema");
        assert!(validator.is_valid(value), "{name}: {value}");
    };
    let created = paid(&t).await;
    conforms("CreatedTransfer", &created);
    let receiver = Arc::new(Receiver::default());
    drain(&t, &receiver).await;
    conforms("Transfer", &receiver.got()[0].1);
}
