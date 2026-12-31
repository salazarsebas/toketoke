//! A fresh database and made up chains for each test. Set `TEST_DATABASE_URL` to a PostgreSQL where the user may
//! create databases, without it these tests do nothing.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use toketoke_server::chain::fake::Fake;
use toketoke_server::config::Config;
use toketoke_server::{App, database, router, work};
use tower::ServiceExt;

pub const ACCOUNT: &str = "GA3W6VXMAOFVPJDIIGSJC7VWMFRDJX3OZF66PATDKDV7HYK26CND6T6J";
pub const REFUND: &str = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx";

/// Attestations end at midnight or at noon UTC. This is the n-th of these times from now, and guardians take the second.
pub fn expiry(n: i64) -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp() / 43_200 + n) * 43_200
}

pub struct Test {
    pub app: App,
    pub chains: Arc<Fake>,
    pub router: Router,
}

pub async fn start(name: &str) -> Option<Test> {
    start_with(name, &[]).await
}

pub async fn start_with(name: &str, settings: &[(&str, &str)]) -> Option<Test> {
    let Ok(base) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL is not set, skipping");
        return None;
    };
    let (server, _) = base.rsplit_once('/').expect("a database in the URL");
    let name = format!("test_{name}_{}", std::process::id());
    let admin = sqlx::PgPool::connect(&base)
        .await
        .expect("the database server");
    for statement in [
        format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
        format!("CREATE DATABASE {name}"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&admin)
            .await
            .expect("a fresh database");
    }
    let url = format!("{server}/{name}");
    let db = database(&url, 8).await.expect("migrations");
    let set = |n: &str| settings.iter().find(|(k, _)| *k == n);
    let config = Config::from(|n| match n {
        "DATABASE_URL" => Some(url.clone()),
        _ if set(n).is_some() => set(n).map(|(_, v)| (*v).into()),
        "WRITES_PER_MINUTE" | "READS_PER_MINUTE" => Some("100000".into()),
        "RELAY_CACHE_MS" => Some("0".into()),
        _ => None,
    })
    .expect("a configuration");
    let chains = Arc::new(Fake::default());
    let app = App {
        db,
        chains: chains.clone(),
        config: Arc::new(config),
    };
    let router = router(app.clone());
    Some(Test {
        app,
        chains,
        router,
    })
}

impl Test {
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        key: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if let Some(key) = key {
            request = request.header("idempotency-key", key);
        }
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).expect("a request"))
            .await
            .expect("an answer");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("a body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.request("GET", path, None, None).await
    }

    pub async fn run(&self, kind: &str) {
        work::run(&self.app, kind)
            .await
            .unwrap_or_else(|e| panic!("{kind}: {e:#}"));
    }

    pub async fn deposit(&self, key: &str) -> Value {
        let body = json!({
            "asset": "btc",
            "source_chain": "bip122:00000008819873e925422c1ff0f99f7c",
            "destination_chain": "stellar:testnet",
            "amount": { "units": "150000", "decimals": 8 },
            "recipient": ACCOUNT,
            "refund_address": REFUND,
        });
        let (status, transfer) = self
            .request("POST", "/v1/transfers", Some(body), Some(key))
            .await;
        assert!(status.is_success(), "{status} {transfer}");
        transfer
    }

    pub async fn withdrawal(&self, key: &str) -> Value {
        let body = json!({
            "asset": "btc",
            "source_chain": "stellar:testnet",
            "destination_chain": "bip122:00000008819873e925422c1ff0f99f7c",
            "amount": { "units": "20000", "decimals": 7 },
            "recipient": REFUND,
            "sender": ACCOUNT,
        });
        let (status, transfer) = self
            .request("POST", "/v1/transfers", Some(body), Some(key))
            .await;
        assert!(status.is_success(), "{status} {transfer}");
        transfer
    }
}
