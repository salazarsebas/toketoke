//! Creating and following transfers.

use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;
use time::OffsetDateTime;
use uuid::Uuid;

use super::network::{self, Amount, Read};
use super::problem::Problem;
use crate::App;
use crate::chain::{Bridge, ChainError, Tip};
use crate::model::{self, Context, SELECT, STELLAR, Transfer, public_id, rfc3339};
use crate::routes;
use crate::webhooks::{self, Hook};
use crate::work::state;

/// How long an unfunded transfer stays open.
const UNFUNDED_HOURS: i64 = 24;
/// Callers without a key. The worker is client 0.
const ANONYMOUS: i32 = 1;
const PAGE: i64 = 20;
const MAX_PAGE: i64 = 100;
const MAX_WAIT_SECONDS: u64 = 30;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub asset: String,
    pub source_chain: String,
    pub destination_chain: String,
    pub amount: Amount,
    pub recipient: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund_address: Option<String>,
    /// Whose the coins are, if the recipient is an account that many share. A decimal string of 64 bits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memo: Option<String>,
    /// Where to send a signed POST for each change of status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook_url: Option<String>,
}

async fn context(app: &App) -> Result<Context, Problem> {
    let mut context = Context::load(&mut *app.db.acquire().await?, app.config.bitcoin).await?;
    context.routes = app.chains.routes().to_vec();
    Ok(context)
}

/// The assets that are on. A transfer of a route that is off cannot be shown, its amounts and chains are unknown.
fn served(app: &App) -> Vec<String> {
    let routes = app.chains.routes().iter().map(|r| r.asset().to_owned());
    routes.chain(["btc".to_owned()]).collect()
}

async fn find(app: &App, id: Uuid) -> Result<Option<Transfer>, Problem> {
    Ok(sqlx::query_as(AssertSqlSafe(format!(
        "{SELECT} WHERE t.id = $1 AND t.asset = ANY($2)"
    )))
    .bind(id)
    .bind(served(app))
    .fetch_optional(&app.db)
    .await?)
}

fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, Problem> {
    let Some(value) = headers.get("idempotency-key") else {
        return Ok(None);
    };
    let key = value.to_str().ok().map(|k| k.trim_matches('"'));
    match key {
        Some(k) if (1..=255).contains(&k.len()) && k.bytes().all(|c| c.is_ascii_graphic()) => {
            Ok(Some(k.into()))
        }
        _ => Err(Problem::invalid(
            "Idempotency-Key is 1 to 255 visible ASCII characters.",
        )),
    }
}

/// The transfer a key already made, if the request is the same.
async fn replay(app: &App, key: &str, hash: &[u8]) -> Result<Option<Response>, Problem> {
    let found: Option<Transfer> = sqlx::query_as(AssertSqlSafe(format!(
        "{SELECT} WHERE t.client_id = $1 AND t.idempotency_key = $2 AND t.asset = ANY($3)"
    )))
    .bind(ANONYMOUS)
    .bind(key)
    .bind(served(app))
    .fetch_optional(&app.db)
    .await?;
    let Some(t) = found else { return Ok(None) };
    if t.request_hash != hash {
        return Err(Problem::refused(
            "idempotency_key_reused",
            "",
            "This key was used for another request.",
        ));
    }
    let body = context(app).await?.view(&t);
    Ok(Some(
        (
            StatusCode::OK,
            [("idempotent-replayed", "true")],
            Json(body),
        )
            .into_response(),
    ))
}

pub(crate) struct New {
    pub id: Uuid,
    pub key: String,
    pub hash: Vec<u8>,
    pub sats: i64,
    pub fee: i64,
    pub stellar: String,
}

pub async fn create(
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> Result<Response, Problem> {
    let Json(request) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let given = idempotency_key(&headers)?;
    let hash = Sha256::digest(serde_json::to_vec(&request).map_err(Problem::internal)?).to_vec();
    if let Some(key) = &given
        && let Some(response) = replay(&app, key, &hash).await?
    {
        return Ok(response);
    }
    let hook = request
        .webhook_url
        .as_deref()
        .map(Hook::new)
        .transpose()
        .map_err(|why| Problem::refused("invalid_webhook_url", "/webhook_url", why))?;
    // Shown in this answer and never again.
    let secret = hook.as_ref().map(Hook::secret);
    if let Some(route) = routes::api::pick(&app, &request.asset)? {
        let (id, key) = fresh(given.as_deref());
        let create = routes::api::create(&app, route, &request, id, key, hash.clone());
        let created = webhooks::NEW.scope(hook, create).await;
        return answer(&app, id, given.as_deref(), &hash, created, secret).await;
    }
    if request.memo.is_some() {
        return Err(Problem::invalid("Bitcoin has no memo."));
    }
    // No instructions are handed out while the chains cannot be read.
    let bridge: Read<Bridge> = network::last(&app, "bridge").await?.recent()?;
    network::last::<Tip>(&app, "bitcoin").await?.recent()?;
    let b = &bridge.value;
    let r = &request;
    let (deposit, sats) = network::check(
        app.config.bitcoin,
        b,
        &r.asset,
        &r.source_chain,
        &r.destination_chain,
        &r.amount,
    )?;
    let stopped = if deposit {
        b.credits_stop.is_some()
    } else {
        b.payouts_stop.is_some()
    };
    if stopped {
        return Err(Problem::refused(
            "route_paused",
            "",
            "This direction is stopped.",
        ));
    }
    if !deposit && network::unfunded(&app).await.is_some() {
        return Err(Problem::refused(
            "route_paused",
            "",
            "Stellar to Bitcoin waits: the wallet that pays the Bitcoin network fee has nothing to spend.",
        ));
    }
    let (id, key) = fresh(given.as_deref());
    let new = New {
        id,
        key,
        hash,
        sats,
        fee: model::fee_sats(b, sats),
        stellar: if deposit {
            r.recipient.clone()
        } else {
            r.sender.clone().unwrap_or_default()
        },
    };
    let create = async {
        if deposit {
            create_deposit(&app, r, &new).await
        } else {
            create_withdrawal(&app, r, &new).await
        }
    };
    let created = webhooks::NEW.scope(hook, create).await;
    answer(&app, id, given.as_deref(), &new.hash, created, secret).await
}

/// The id of a new transfer, and the key it is stored under.
fn fresh(given: Option<&str>) -> (Uuid, String) {
    let id = Uuid::now_v7();
    (
        id,
        given.map_or_else(|| format!("none:{id}"), str::to_owned),
    )
}

async fn answer(
    app: &App,
    id: Uuid,
    given: Option<&str>,
    hash: &[u8],
    created: Result<(), Problem>,
    webhook_secret: Option<String>,
) -> Result<Response, Problem> {
    if let Err(problem) = created {
        // Another request with the same key got there first.
        if let Some(key) = given
            && let Some(response) = replay(app, key, hash).await?
        {
            return Ok(response);
        }
        return Err(problem);
    }
    let transfer = find(app, id)
        .await?
        .ok_or_else(|| Problem::internal("the new transfer is gone"))?;
    let mut body = context(app).await?.view(&transfer);
    if let Some(secret) = webhook_secret {
        body["webhook_secret"] = Value::String(secret);
    }
    let location = format!("/v1/transfers/{}", public_id("tr", id));
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(body),
    )
        .into_response())
}

pub(crate) fn invalid_address(pointer: &'static str, detail: &str) -> Problem {
    Problem::refused("invalid_address", pointer, detail)
}

async fn create_deposit(app: &App, r: &Request, new: &New) -> Result<(), Problem> {
    if r.sender.is_some() {
        return Err(Problem::invalid("A deposit has no sender."));
    }
    if !app.chains.valid_stellar_address(&r.recipient) {
        return Err(invalid_address(
            "/recipient",
            "A Stellar account or contract address.",
        ));
    }
    let refund_address = r.refund_address.as_deref().ok_or_else(|| {
        invalid_address(
            "/refund_address",
            &format!(
                "A deposit needs a {} address of yours to fall back to.",
                app.config.bitcoin.address_start()
            ),
        )
    })?;
    let salt: i64 = sqlx::query_scalar("SELECT nextval('deposit_salt')")
        .fetch_one(&app.db)
        .await?;
    let salt = u32::try_from(salt).map_err(Problem::internal)?;
    let script = app
        .chains
        .deposit_script(&r.recipient, salt, refund_address)
        .await
        .map_err(|e| match e {
            ChainError::Refused(detail) => invalid_address("/refund_address", &detail),
            other => other.into(),
        })?;
    let mut tx = app.db.begin().await?;
    let address: i32 = sqlx::query_scalar(
        "INSERT INTO deposit_addresses (client_id, address, recipient, refund_address, refund, salt, version, \
         witness_script, script) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(ANONYMOUS)
    .bind(&script.address)
    .bind(&r.recipient)
    .bind(refund_address)
    .bind(&script.refund)
    .bind(i64::from(salt))
    .bind(i64::from(script.version))
    .bind(&script.witness_script)
    .bind(&script.script_pubkey)
    .fetch_one(&mut *tx)
    .await?;
    insert(
        &mut tx,
        new,
        Side {
            direction: "deposit",
            asset: "btc",
            address: Some(address),
            ..Side::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn create_withdrawal(app: &App, r: &Request, new: &New) -> Result<(), Problem> {
    if r.refund_address.is_some() {
        return Err(Problem::invalid(
            "A withdrawal returns to its sender, it has no refund_address.",
        ));
    }
    let sender = r
        .sender
        .as_deref()
        .filter(|s| app.chains.valid_stellar_address(s))
        .ok_or_else(|| invalid_address("/sender", "The Stellar account that signs the request."))?;
    let script = app.chains.output_script(&r.recipient).ok_or_else(|| {
        let wanted = format!("A {} address.", app.config.bitcoin.name());
        invalid_address("/recipient", &wanted)
    })?;
    let salt: [u8; 32] = Sha256::digest(public_id("tr", new.id).as_bytes()).into();
    let withdrawal = app.chains.withdrawal_id(sender, &salt)?;
    let units = i128::from(new.sats / model::SATS_PER_UNIT);
    let arguments: Vec<Value> = app
        .chains
        .request_arguments(sender, &salt, units, &script)?
        .into_iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    let mut tx = app.db.begin().await?;
    let side = Side {
        direction: "withdrawal",
        asset: "btc",
        external: Some(&r.recipient),
        withdrawal: Some(&withdrawal),
        arguments: Some(json!(arguments)),
        ..Side::default()
    };
    insert(&mut tx, new, side).await?;
    tx.commit().await?;
    Ok(())
}

/// What differs between the two directions.
#[derive(Default)]
pub(crate) struct Side<'a> {
    pub direction: &'a str,
    pub asset: &'a str,
    pub address: Option<i32>,
    pub commit: Option<&'a [u8; 32]>,
    pub external: Option<&'a str>,
    pub withdrawal: Option<&'a [u8; 32]>,
    pub arguments: Option<Value>,
}

pub(crate) async fn insert(
    db: &mut sqlx::PgConnection,
    new: &New,
    side: Side<'_>,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, external_address, deposit_address_id, withdrawal_id, message_id, call_arguments, \
         source_chain_name, expires_at, asset, route_commit) \
         VALUES ($1, $2, $3, $4, $5, 'awaiting_funds', $6, $7, $8, $9, $10, $11, $11, $12, $13, $14, $15, $16)",
    )
    .bind(new.id)
    .bind(ANONYMOUS)
    .bind(&new.key)
    .bind(&new.hash)
    .bind(side.direction)
    .bind(new.sats)
    .bind(new.fee)
    .bind(&new.stellar)
    .bind(side.external)
    .bind(side.address)
    .bind(side.withdrawal.map(<[u8; 32]>::as_slice))
    .bind(side.arguments.map(sqlx::types::Json))
    .bind(match side.direction {
        "withdrawal" => "stellar",
        _ if side.asset == "btc" => "bitcoin",
        _ => side.asset,
    })
    .bind(OffsetDateTime::now_utc() + time::Duration::hours(UNFUNDED_HOURS))
    .bind(side.asset)
    .bind(side.commit.map(<[u8; 32]>::as_slice))
    .execute(&mut *db)
    .await?;
    if let Ok(Some(hook)) = webhooks::NEW.try_with(Clone::clone) {
        webhooks::register(db, new.id, &hook).await?;
    }
    state::record(
        db,
        new.id,
        1,
        "awaiting_funds",
        None,
        None,
        "Instructions issued.",
        None,
    )
    .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Page {
    address: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
}

pub async fn list(
    State(app): State<App>,
    Query(page): Query<Page>,
) -> Result<Json<Value>, Problem> {
    let limit = page.limit.unwrap_or(PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(Problem::invalid("limit is 1 to 100."));
    }
    // Always a cursor, so the index is used the same way on every page.
    let before = match &page.cursor {
        Some(c) => model::parse_id("tr", c).ok_or_else(|| Problem::invalid("Unknown cursor."))?,
        None => Uuid::max(),
    };
    let filter = match &page.address {
        None => "",
        Some(a) if a.len() <= 100 => {
            " AND t.id IN ( \
             (SELECT id FROM transfers WHERE stellar_address = $3 AND source_tx IS NOT NULL AND id < $1 \
              ORDER BY id DESC LIMIT $2) UNION \
             (SELECT id FROM transfers WHERE external_address = $3 AND source_tx IS NOT NULL AND id < $1 \
              ORDER BY id DESC LIMIT $2) UNION \
             (SELECT x.id FROM transfers x JOIN deposit_addresses d ON d.id = x.deposit_address_id \
              WHERE (d.address = $3 OR d.refund_address = $3) AND x.source_tx IS NOT NULL AND x.id < $1 \
              ORDER BY x.id DESC LIMIT $2) UNION \
             (SELECT x.id FROM transfers x JOIN route_addresses d ON d.asset IN (x.asset, 'retired:' || x.asset) AND d.commit = x.route_commit \
              WHERE (d.address = $3 OR d.refund_address = $3) AND x.source_tx IS NOT NULL AND x.id < $1 ORDER BY x.id DESC LIMIT $2))"
        }
        Some(_) => return Err(Problem::invalid("That is not an address.")),
    };
    // Only what something arrived for. A deposit address is nobody else's business before it is paid.
    let assets = if page.address.is_some() { 4 } else { 3 };
    let query = format!(
        "{SELECT} WHERE t.source_tx IS NOT NULL AND t.id < $1 AND t.asset = ANY(${assets}){filter} \
         ORDER BY t.id DESC LIMIT $2"
    );
    let mut query = sqlx::query_as::<_, Transfer>(AssertSqlSafe(query))
        .bind(before)
        .bind(limit + 1);
    if let Some(address) = &page.address {
        query = query.bind(address);
    }
    query = query.bind(served(&app));
    let mut rows = query.fetch_all(&app.db).await?;
    let more = rows.len() > usize::try_from(limit).unwrap_or(0);
    if more {
        rows.pop();
    }
    let next = rows.last().filter(|_| more).map(|t| public_id("tr", t.id));
    let context = context(&app).await?;
    let data: Vec<Value> = rows.iter().map(|t| context.view(t)).collect();
    Ok(Json(json!({ "data": data, "next_cursor": next })))
}

#[derive(Deserialize)]
pub struct Wait {
    wait: Option<u64>,
    after_version: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Entry {
    seq: i32,
    status: String,
    step: Option<String>,
    reason: Option<String>,
    detail: String,
    tx_chain: Option<String>,
    tx_hash: Option<Vec<u8>>,
    at: OffsetDateTime,
}

pub async fn read(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(wait): Query<Wait>,
) -> Result<Json<Value>, Problem> {
    let unknown = || {
        Problem::new(
            StatusCode::NOT_FOUND,
            "transfer_not_found",
            "No such transfer.",
        )
    };
    let id = model::parse_id("tr", &id).ok_or_else(unknown)?;
    let seconds = wait.wait.unwrap_or(0);
    if seconds > MAX_WAIT_SECONDS {
        return Err(Problem::invalid("wait is 0 to 30."));
    }
    let until = Instant::now() + Duration::from_secs(seconds);
    let after = wait.after_version.unwrap_or(0);
    let transfer = loop {
        let t = find(&app, id).await?.ok_or_else(unknown)?;
        if i64::from(t.version) > after || Instant::now() >= until {
            break t;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let history: Vec<Entry> = sqlx::query_as(
        "SELECT seq, status, step, reason, detail, tx_chain, tx_hash, at FROM transfer_events \
         WHERE transfer_id = $1 AND seq <= $2 ORDER BY seq",
    )
    .bind(id)
    .bind(transfer.version)
    .fetch_all(&app.db)
    .await?;
    let context = context(&app).await?;
    let mut body = context.view(&transfer);
    let entries: Vec<Value> = history
        .iter()
        .map(|e| entry(&body, transfer.direction == "deposit", e))
        .collect();
    body["history"] = Value::Array(entries);
    Ok(Json(body))
}

/// One line of history, with the current view of its transaction and its confirmations.
fn entry(view: &Value, deposit: bool, e: &Entry) -> Value {
    let side = match e.tx_chain.as_deref() {
        Some("destination") => Some("destination_transaction"),
        Some("source") if deposit => Some("refund_transaction"),
        Some("source") => Some("source_transaction"),
        _ => None,
    };
    let transaction = side.map(|s| &view[s]).filter(|t| {
        e.tx_hash.as_ref().is_some_and(|h| {
            t["hash"] == hex::encode(h)
                || t["hash"] == model::bitcoin_hex(h)
                || std::str::from_utf8(h).is_ok_and(|text| t["hash"] == text)
        })
    });
    json!({ "version": e.seq, "status": e.status, "step": e.step, "reason": e.reason,
            "transaction": transaction, "detail": e.detail, "at": rfc3339(e.at) })
}

pub async fn lookup(
    State(app): State<App>,
    Path((chain, hash)): Path<(String, String)>,
) -> Result<Json<Value>, Problem> {
    let route = app
        .chains
        .routes()
        .iter()
        .find(|r| r.deployment.chain == chain);
    if let Some(route) = route {
        return routes::api::lookup(&app, route, chain, hash, context(&app).await?).await;
    }
    let bitcoin = match chain.as_str() {
        c if c == app.config.bitcoin.chain() => true,
        STELLAR => false,
        _ => return Err(Problem::invalid("Unknown chain.")),
    };
    let lower = hash.len() == 64
        && hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    let mut bytes: [u8; 32] = hex::decode(&hash)
        .ok()
        .filter(|_| lower)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Problem::invalid("A transaction hash is 64 lower case hex digits."))?;
    if bitcoin {
        bytes.reverse();
    }
    // A payout hash is a Bitcoin hash, a credit or request hash a Stellar one: the direction says which side.
    let (source, destination) = if bitcoin {
        ("deposit", "withdrawal")
    } else {
        ("withdrawal", "deposit")
    };
    let rows: Vec<Transfer> = sqlx::query_as(AssertSqlSafe(format!(
        "{SELECT} WHERE (t.source_tx = $1 AND t.direction = $2) OR (t.dest_tx = $1 AND t.direction = $3) \
         OR (t.refund_tx = $1 AND t.direction = $2) ORDER BY t.id DESC LIMIT 100"
    )))
    .bind(bytes.as_slice())
    .bind(source)
    .bind(destination)
    .fetch_all(&app.db)
    .await?;
    let result = if !rows.is_empty() {
        "tracked"
    } else {
        let known = if bitcoin {
            app.chains.bitcoin_confirmations(&bytes).await?.is_some()
        } else {
            app.chains.stellar_transaction(&bytes).await?.is_some()
        };
        if known { "unrelated" } else { "not_seen" }
    };
    let height = if bitcoin {
        network::last::<Tip>(&app, "bitcoin").await?.value.height
    } else {
        network::last::<Bridge>(&app, "bridge").await?.value.ledger
    };
    let context = context(&app).await?;
    Ok(Json(json!({
        "chain": chain,
        "hash": hash,
        "result": result,
        "transfers": rows.iter().map(|t| context.view(t)).collect::<Vec<_>>(),
        "chain_height": height,
        "checked_at": rfc3339(OffsetDateTime::now_utc()),
    })))
}
