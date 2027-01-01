//! Where guardians learn what needs a signature and hand it in. They log in to nothing: every signature is checked
//! against the keys on Stellar before it is stored, and they verify everything they are told against the chains.

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;
use time::OffsetDateTime;
use tokio::sync::Mutex;

use crate::App;
use crate::api::network::{self, Read};
use crate::api::problem::Problem;
use crate::chain::{Bridge, Deposit, Tip};
use crate::model::{self, bitcoin_hex};
use crate::work::deposits::{FRESH_BLOCKS, OPEN, Open};
use crate::{routes, thruput};

/// Guardians leave an attestation that expires later than this alone.
pub(crate) const RENEW_SECONDS: i64 = 3600;
/// The registry accepts an attestation that lives at most this long.
const MOST_VALID_SECONDS: i64 = 86_400 + 60;
/// Attestations end at these times of the day and at no others. So those of several guardians fit together, and one of
/// them cannot store thousands for the same deposit.
const PERIOD: i64 = 43_200;
/// Far more than the largest request: one signature per input of a payout.
const BODY_LIMIT: usize = 16 * 1024;

pub fn router() -> Router<App> {
    Router::new()
        .route("/relay/v1/work", get(work))
        .route("/relay/v1/attestations", post(attestation))
        .route("/relay/v1/signatures", post(signatures))
        .route(
            "/relay/v1/route-attestations",
            post(routes::relay::attestation),
        )
        .route("/relay/v1/route-signatures", post(routes::relay::signature))
        .route("/relay/v1/route-sweeps", post(routes::relay::sweep))
        .route("/relay/v1/route-lives", post(routes::relay::life))
        .route(
            "/relay/v1/burn-attestations",
            post(thruput::relay::attestation),
        )
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(Extension(Shared::default()))
}

pub(crate) fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn terms(d: &Deposit) -> Value {
    json!({
        "txid": bitcoin_hex(&d.txid),
        "vout": d.vout,
        "terms": { "version": d.terms.version, "to": d.terms.to, "salt": d.terms.salt,
                   "refund": hex::encode(&d.terms.refund) },
    })
}

/// The last answer of `work`. Whoever holds the lock computes it, the others wait and read the same one.
type Shared = Arc<Mutex<Option<(Instant, Value)>>>;

/// Nobody logs in, so however many ask, the chains are read once.
async fn work(
    State(app): State<App>,
    Extension(shared): Extension<Shared>,
) -> Result<Json<Value>, Problem> {
    let mut last = shared.lock().await;
    if let Some((at, value)) = last.as_ref()
        && at.elapsed() < app.config.relay_cache
    {
        return Ok(Json(value.clone()));
    }
    let value = gather(&app).await?;
    *last = Some((Instant::now(), value.clone()));
    Ok(Json(value))
}

/// Only what can be signed now: rows that cannot move on never take the places of those that can. The bridge takes
/// attestations that expire together, so a deposit is offered until enough of those are there.
async fn gather(app: &App) -> Result<Value, Problem> {
    let bridge: Read<Bridge> = network::last(app, "bridge").await?;
    let tip: Read<Tip> = network::last(app, "bitcoin").await?;
    let b = bridge.value;
    let tip = i64::try_from(tip.value.height).map_err(Problem::internal)?;
    let open: Vec<Open> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{OPEN} AND d.height BETWEEN $1 AND $2 AND d.sats >= $3 AND NOT EXISTS (SELECT 1 FROM attestations s \
         WHERE s.txid = d.txid AND s.vout = d.vout AND s.guardian_set = $4 AND s.expiry > $5 \
         GROUP BY s.expiry HAVING count(*) >= $6) \
         AND EXISTS (SELECT 1 FROM transfers t \
         WHERE t.direction = 'deposit' AND t.source_tx = d.txid AND t.source_index = d.vout AND t.status = 'authorizing') \
         ORDER BY d.first_seen LIMIT 100"
    )))
    .bind(tip - FRESH_BLOCKS + 1)
    .bind(tip - i64::from(b.confirmations) + 1)
    .bind(i64::try_from(b.minimum_sats).map_err(Problem::internal)?)
    .bind(i64::from(b.guardian_set))
    .bind(now() + RENEW_SECONDS)
    .bind(i64::from(b.guardian_threshold))
    .fetch_all(&app.db)
    .await?;
    let deposits: Vec<Value> = open
        .iter()
        .map(|o| o.deposit().map(|d| terms(&d)))
        .collect::<Result<_, _>>()
        .map_err(Problem::internal)?;
    // In turn: never offered first, then the longest ago. Records that nobody signs cannot hide the next one.
    let orders: Vec<Vec<u8>> = sqlx::query_scalar(
        "WITH next AS (SELECT txid FROM orders WHERE state = 'signing' AND NOT unfunded \
         ORDER BY offered_at NULLS FIRST, created_at DESC LIMIT 50 FOR UPDATE SKIP LOCKED) \
         UPDATE orders SET offered_at = clock_timestamp() FROM next WHERE orders.txid = next.txid RETURNING orders.txid",
    )
    .fetch_all(&app.db)
    .await?;
    let orders: Vec<String> = orders
        .iter()
        .map(|txid| bitcoin_hex(&model::bytes32(txid)))
        .collect();
    let mut work = json!({ "deposits": deposits, "orders": orders });
    if !app.chains.routes().is_empty() {
        let routes = routes::relay::work(app).await?;
        work["sweeps"] = Value::Array(routes.sweeps);
        work["credits"] = Value::Array(routes.credits);
        work["releases"] = Value::Array(routes.releases);
    }
    if app.chains.thruput().is_some() {
        work["burns"] = Value::Array(thruput::relay::work(app).await?);
    }
    Ok(work)
}

pub(crate) fn bytes(text: &str) -> Result<Vec<u8>, Problem> {
    hex::decode(text).map_err(|_| Problem::invalid("Expected hex."))
}

/// A Bitcoin transaction id in the order tools show it, to the order the chain hashes.
fn txid(text: &str) -> Result<[u8; 32], Problem> {
    let mut id: [u8; 32] = bytes(text)?
        .try_into()
        .map_err(|_| Problem::invalid("A txid is 32 bytes."))?;
    id.reverse();
    Ok(id)
}

pub(crate) fn refused(detail: &str) -> Problem {
    Problem::refused("invalid_request", "/signature", detail)
}

/// Found out only by asking the chains, so these are counted (`web::Guard`).
pub(crate) fn wrong_signature(detail: &str) -> Problem {
    Problem::new(StatusCode::FORBIDDEN, "invalid_signature", detail)
}

#[derive(Deserialize)]
struct Attestation {
    txid: String,
    vout: u32,
    guardian_set: u32,
    expiry: u64,
    key: String,
    signature: String,
}

/// When an attestation ends, if it may end then.
pub(crate) fn expiry(seconds: u64) -> Result<i64, Problem> {
    let expiry = i64::try_from(seconds).map_err(|_| refused("The expiry is too far."))?;
    if expiry <= now() || expiry > now() + MOST_VALID_SECONDS {
        return Err(refused("The expiry is past or more than a day away."));
    }
    if expiry % PERIOD != 0 {
        return Err(refused("The expiry is neither midnight nor noon UTC."));
    }
    Ok(expiry)
}

async fn attestation(
    State(app): State<App>,
    body: Result<Json<Attestation>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(a) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let id = txid(&a.txid)?;
    let (key, signature) = (bytes(&a.key)?, bytes(&a.signature)?);
    let expiry = expiry(a.expiry)?;
    let vout = i32::try_from(a.vout).map_err(|_| Problem::invalid("No such output."))?;
    let open: Option<Open> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{OPEN} AND d.txid = $1 AND d.vout = $2"
    )))
    .bind(id.as_slice())
    .bind(vout)
    .fetch_optional(&app.db)
    .await?;
    let open = open.ok_or_else(|| refused("No deposit is waiting for this."))?;
    let deposit = open.deposit().map_err(Problem::internal)?;
    if !app
        .chains
        .check_attestation(&deposit, a.guardian_set, a.expiry, &key, &signature)
        .await?
    {
        return Err(wrong_signature(
            "Not a guardian's signature of this deposit.",
        ));
    }
    sqlx::query(
        "INSERT INTO attestations (txid, vout, guardian_set, expiry, key, signature) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
    )
    .bind(id.as_slice())
    .bind(vout)
    .bind(i64::from(a.guardian_set))
    .bind(expiry)
    .bind(key)
    .bind(signature)
    .execute(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Signatures {
    order: String,
    key: String,
    signatures: Vec<String>,
}

async fn signatures(
    State(app): State<App>,
    body: Result<Json<Signatures>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(s) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let order = txid(&s.order)?;
    let key = bytes(&s.key)?;
    let signatures = s
        .signatures
        .iter()
        .map(|x| bytes(x))
        .collect::<Result<Vec<_>, _>>()?;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM orders WHERE txid = $1 AND state IN ('signing','broadcast','mined'))",
    )
    .bind(order.as_slice())
    .fetch_one(&app.db)
    .await?;
    if !known {
        return Err(refused("No such order is waiting for signatures."));
    }
    if !app
        .chains
        .check_payout_signatures(&order, &key, &signatures)
        .await?
    {
        return Err(wrong_signature(
            "Not the signatures of a vault key over this order.",
        ));
    }
    sqlx::query(
        "INSERT INTO payout_signatures (order_txid, key, signatures) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(order.as_slice())
    .bind(key)
    .bind(signatures)
    .execute(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
