//! What can move, for how much, and whether it works right now. Every number is one the worker read from a chain,
//! with the time it was read.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::problem::Problem;
use crate::App;
use crate::chain::{Bridge, FeeWallet, Stop, Tip};
use crate::model::{
    self, BITCOIN_DECIMALS, SATS_PER_UNIT, STELLAR, STELLAR_DECIMALS, amount, rfc3339,
};
use crate::routes;

/// A reading older than this is degraded, older than the second it is down.
const STALE_SECONDS: i64 = 60;
const DOWN_SECONDS: i64 = 600;
/// The light client may be this far behind the Bitcoin tip, about four hours.
const LIGHT_CLIENT_LAG_BLOCKS: u64 = 24;
/// One Bitcoin block, for estimates.
const BLOCK_SECONDS: u32 = 600;
/// Attesting, approving and sending, for estimates.
const HANDLING_SECONDS: u32 = 120;

pub struct Read<T> {
    pub value: T,
    pub observed_at: OffsetDateTime,
}

impl<T> Read<T> {
    /// An error if it is too old to send anybody's money by.
    pub fn recent(self) -> Result<Self, Problem> {
        match self.health() {
            "down" => Err(Problem::unknown_chain_state()),
            _ => Ok(self),
        }
    }

    pub fn health(&self) -> &'static str {
        match (OffsetDateTime::now_utc() - self.observed_at).whole_seconds() {
            a if a <= STALE_SECONDS => "operational",
            a if a <= DOWN_SECONDS => "degraded",
            _ => "down",
        }
    }
}

/// The last reading of `name`. An error when there never was one.
pub async fn last<T: serde::de::DeserializeOwned>(
    app: &App,
    name: &str,
) -> Result<Read<T>, Problem> {
    let row: Option<(sqlx::types::Json<Value>, OffsetDateTime)> =
        sqlx::query_as("SELECT value, observed_at FROM snapshots WHERE name = $1")
            .bind(name)
            .fetch_optional(&app.db)
            .await?;
    let (value, observed_at) = row.ok_or_else(Problem::unknown_chain_state)?;
    let value = serde_json::from_value(value.0).map_err(Problem::internal)?;
    Ok(Read { value, observed_at })
}

pub fn time(seconds: u64) -> Option<String> {
    let at = OffsetDateTime::from_unix_timestamp(i64::try_from(seconds).ok()?).ok()?;
    Some(rfc3339(at))
}

fn sats(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn units(sats: i64) -> Value {
    amount(sats, BITCOIN_DECIMALS)
}

/// Why nobody could pay the miner of a payout, as last read. Not knowing is a reason too.
pub async fn unfunded(app: &App) -> Option<&'static str> {
    match last::<FeeWallet>(app, "fee_wallet")
        .await
        .and_then(Read::recent)
    {
        Ok(wallet) => (wallet.value.missing() > 0).then_some("fee_wallet_empty"),
        Err(_) => Some("fee_wallet_unread"),
    }
}

/// The smallest request, in satoshis, whose payout after the fee still reaches the smallest payout.
pub fn smallest_withdrawal(b: &Bridge) -> i64 {
    let floor = sats(b.minimum_sats);
    let mut request = (floor + model::fee_sats(b, floor)) / SATS_PER_UNIT * SATS_PER_UNIT;
    while request - model::fee_sats(b, request) < floor {
        request += SATS_PER_UNIT;
    }
    request
}

/// The largest withdrawal that the reserve can pay. What is left has to be a coin that the bridge accepts, so that much
/// stays behind.
fn payable(b: &Bridge) -> u64 {
    let most = b.issued_sats.saturating_sub(b.smallest_coin_sats);
    if sats(most) < smallest_withdrawal(b) {
        0
    } else {
        most
    }
}

fn behind(b: &Bridge, tip: &Tip) -> bool {
    tip.height.saturating_sub(b.light_height) > LIGHT_CLIENT_LAG_BLOCKS
}

struct Direction {
    status: &'static str,
    reason: Option<&'static str>,
    stop: Option<Stop>,
    available: i64,
    maximum: i64,
    minimum: i64,
}

fn direction(
    b: &Read<Bridge>,
    tip: &Tip,
    unfunded: Option<&'static str>,
    deposit: bool,
) -> Direction {
    let bridge = &b.value;
    let stop = if deposit {
        bridge.credits_stop.clone()
    } else {
        bridge.payouts_stop.clone()
    };
    let (status, reason) = if stop.is_some() {
        ("stopped", Some("stopped"))
    } else if b.health() == "down" {
        ("unavailable", Some("bridge_unread"))
    } else if behind(bridge, tip) {
        ("unavailable", Some("light_client_behind"))
    } else if !deposit && unfunded.is_some() {
        ("unavailable", unfunded)
    } else {
        ("open", None)
    };
    let (available, maximum, minimum) = if deposit {
        (
            bridge.issue_available_sats,
            bridge.maximum_deposit_sats,
            sats(bridge.minimum_sats),
        )
    } else {
        (
            bridge.payout_available_sats.min(payable(bridge)),
            bridge.maximum_payout_sats,
            smallest_withdrawal(bridge),
        )
    };
    Direction {
        status,
        reason,
        stop,
        available: match status {
            "open" => sats(available.min(maximum)),
            _ => 0,
        },
        maximum: sats(maximum),
        minimum,
    }
}

/// Stopped or resumed, by whom, until when, at what time.
type StopRow = (bool, Option<String>, Option<i64>, Option<i64>);
/// Key, chain, transaction, time.
type Signing = (Vec<u8>, String, Vec<u8>, i64);

/// Who stopped a direction and since when, from the stored events. Nothing is said if the newest one does not fit
/// what the bridge says now, because then an event was missed.
async fn stopper(
    app: &App,
    deposit: bool,
    until: Option<u64>,
) -> Result<(Option<String>, Option<u64>), Problem> {
    let events: Vec<StopRow> = sqlx::query_as(
        "SELECT stopped, by_account, until, at FROM stop_events WHERE direction = $1 ORDER BY ledger DESC LIMIT 50",
    )
    .bind(if deposit { "deposit" } else { "withdrawal" })
    .fetch_all(&app.db)
    .await?;
    let number = |n: Option<i64>| n.and_then(|n| u64::try_from(n).ok());
    let Some((true, by, newest_until, mut since)) = events.first().cloned() else {
        return Ok((None, None));
    };
    if number(newest_until) != until {
        return Ok((None, None));
    }
    // Earlier stops belong to the same one while nothing ended it in between.
    for (stopped, _, earlier_until, at) in events.into_iter().skip(1) {
        let ran_out = matches!((earlier_until, since), (Some(end), Some(start)) if end < start);
        if !stopped || ran_out {
            break;
        }
        since = at;
    }
    Ok((by, number(since)))
}

pub async fn status(State(app): State<App>) -> Result<Json<Value>, Problem> {
    let bridge: Read<Bridge> = last(&app, "bridge").await?;
    let tip: Read<Tip> = last(&app, "bitcoin").await?;
    let unfunded = unfunded(&app).await;
    let b = &bridge.value;
    let mut directions = Vec::new();
    for deposit in [true, false] {
        let d = direction(&bridge, &tip.value, unfunded, deposit);
        let (by, since) = match &d.stop {
            Some(stop) => stopper(&app, deposit, stop.until).await?,
            None => (None, None),
        };
        directions.push({
            json!({
                "asset": "btc",
                "direction": if deposit { "deposit" } else { "withdrawal" },
                "status": d.status,
                "since": since.and_then(time),
                "stopped_by": by,
                "until": d.stop.as_ref().and_then(|s| s.until).and_then(time),
                "reason": d.reason,
                "available": units(d.available),
                "maximum": units(d.maximum),
                "total_remaining": deposit.then(|| units(sats(b.issue_total_remaining_sats))),
            })
        });
    }
    let readings = routes::api::readings(&app).await?;
    for (route, read) in &readings {
        directions.extend(routes::api::directions(route, read.as_ref()));
    }
    let last: Vec<Signing> = sqlx::query_as("SELECT key, chain, tx, at FROM last_signed")
        .fetch_all(&app.db)
        .await?;
    let members: Vec<Value> = b
        .members
        .iter()
        .map(|m| {
            let keys: Vec<Vec<u8>> = [&m.vault_key, &m.attestation_key]
                .into_iter()
                .flatten()
                .filter_map(|k| hex::decode(k).ok())
                .collect();
            let signed = last
                .iter()
                .filter(|(key, ..)| keys.contains(key))
                .max_by_key(|row| row.3);
            json!({
                "name": m.name,
                "role": if m.cosigner { "cosigner" } else { "operator" },
                "account": m.account,
                "key": m.vault_key,
                "last_signed_at": signed.and_then(|row| u64::try_from(row.3).ok()).and_then(time),
                "last_signed_url": signed.and_then(|(_, chain, tx, _)| model::explorer(chain, tx)),
            })
        })
        .collect();
    let chain =
        |id: &str, name: &str, status: &str, height: u64, block: u64, at: OffsetDateTime| {
            json!({ "chain": id, "name": name, "status": status, "height": height,
                "block_time": time(block), "observed_at": rfc3339(at) })
        };
    let mut bitcoin = chain(
        app.config.bitcoin.chain(),
        app.config.bitcoin.name(),
        tip.health(),
        tip.value.height,
        tip.value.time,
        tip.observed_at,
    );
    bitcoin["light_client_height"] = json!(b.light_height);
    let stellar = chain(
        STELLAR,
        "Stellar testnet",
        bridge.health(),
        b.ledger,
        b.ledger_time,
        bridge.observed_at,
    );
    let health = [tip.health(), bridge.health()];
    let status = if health.contains(&"down") {
        "down"
    } else if health.contains(&"degraded") || directions.iter().any(|d| d["status"] != "open") {
        "degraded"
    } else {
        "operational"
    };
    let mut chains = vec![bitcoin, stellar];
    for (route, read) in &readings {
        if let Some(read) = read {
            let d = &route.deployment;
            let at = read.observed_at;
            let s = &read.value;
            chains.push(chain(
                &d.chain,
                &d.chain_name,
                read.health(),
                s.height,
                s.time,
                at,
            ));
        }
    }
    let vaults: Vec<Value> = readings
        .iter()
        .filter_map(|(route, read)| routes::api::vault(route, read.as_ref()))
        .collect();
    Ok(Json(json!({
        "status": status,
        "vaults": vaults,
        "checked_at": rfc3339(OffsetDateTime::now_utc()),
        "contracts": {
            "bridge": b.bridge_contract,
            "bitcoin_client": b.bitcoin_client_contract,
            "guardian_registry": b.guardian_registry_contract,
            "issuer": b.issuer_contract,
            "token": b.token_contract,
        },
        "directions": directions,
        "chains": chains,
        "guardians": { "set": b.guardian_set, "vault_version": b.vault_version, "members": members },
    })))
}

pub async fn assets(State(app): State<App>) -> Result<Json<Value>, Problem> {
    let b: Read<Bridge> = last(&app, "bridge").await?;
    let mut data = vec![json!({
        "id": "btc",
        "symbol": "BTC",
        "name": "Bitcoin",
        "deployments": [
            { "chain": app.config.bitcoin.chain(), "chain_name": app.config.bitcoin.name(), "kind": "native", "reference": null,
              "contract": null, "decimals": BITCOIN_DECIMALS },
            { "chain": STELLAR, "chain_name": "Stellar testnet", "kind": "stellar_asset",
              "reference": b.value.token_asset, "contract": b.value.token_contract, "decimals": STELLAR_DECIMALS },
        ],
    })];
    data.extend(app.chains.routes().iter().map(|r| routes::api::asset(r)));
    Ok(Json(json!({ "data": data })))
}

#[derive(Deserialize)]
pub struct RouteFilter {
    asset: Option<String>,
    direction: Option<String>,
}

pub async fn routes(
    State(app): State<App>,
    Query(filter): Query<RouteFilter>,
) -> Result<Json<Value>, Problem> {
    if filter
        .direction
        .as_deref()
        .is_some_and(|d| d != "deposit" && d != "withdrawal")
    {
        return Err(Problem::invalid("direction is deposit or withdrawal."));
    }
    let bridge: Read<Bridge> = last(&app, "bridge").await?;
    let tip: Read<Tip> = last(&app, "bitcoin").await?;
    let unfunded = unfunded(&app).await;
    let b = &bridge.value;
    let bitcoin = app.config.bitcoin.chain();
    let mut data: Vec<Value> = [(true, "deposit"), (false, "withdrawal")]
        .into_iter()
        .filter(|(_, name)| filter.direction.as_deref().is_none_or(|d| d == *name))
        .filter(|_| filter.asset.as_deref().is_none_or(|a| a == "btc"))
        .map(|(deposit, name)| {
            let d = direction(&bridge, &tip.value, unfunded, deposit);
            let (source, destination, from, to) = if deposit {
                (bitcoin, STELLAR, BITCOIN_DECIMALS, STELLAR_DECIMALS)
            } else {
                (STELLAR, bitcoin, STELLAR_DECIMALS, BITCOIN_DECIMALS)
            };
            json!({
                "asset": "btc",
                "direction": name,
                "source_chain": source,
                "destination_chain": destination,
                "status": if d.status == "open" { "open" } else { "paused" },
                "reason": d.reason,
                "minimum": amount(d.minimum, from),
                "maximum": amount(d.maximum, from),
                "available": amount(d.available, from),
                "fee": { "basis_points": b.fee_basis_points, "minimum": amount(sats(b.fee_floor_sats), to) },
                "source_confirmations": if deposit { b.confirmations } else { 1 },
                "destination_confirmations": if deposit { 1 } else { b.confirmations },
                "estimated_seconds": estimate(b),
            })
        })
        .collect();
    for (route, read) in routes::api::readings(&app).await? {
        if filter.asset.as_deref().is_none_or(|a| a == route.asset()) {
            let entries = routes::api::routes(&route, read.as_ref()).into_iter();
            data.extend(entries.filter(|r| {
                let direction = filter.direction.as_deref();
                direction.is_none_or(|d| r["direction"] == d)
            }));
        }
    }
    Ok(Json(json!({ "data": data })))
}

fn estimate(b: &Bridge) -> u32 {
    b.confirmations * BLOCK_SECONDS + HANDLING_SECONDS
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Amount {
    pub units: String,
    pub decimals: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuoteRequest {
    pub asset: String,
    pub source_chain: String,
    pub destination_chain: String,
    pub amount: Amount,
}

/// The units of a request, if they are written as a whole number.
pub fn whole_number(amount: &Amount) -> Result<&str, Problem> {
    let digits = &amount.units;
    let canonical = !digits.is_empty()
        && digits.len() <= 38
        && digits.bytes().all(|c| c.is_ascii_digit())
        && (digits.len() == 1 || !digits.starts_with('0'));
    if !canonical {
        return Err(Problem::invalid(
            "amount.units is a whole number written as a string.",
        ));
    }
    Ok(digits)
}

pub fn above() -> Problem {
    Problem::refused(
        "amount_above_maximum",
        "/amount/units",
        "Above the largest single transfer.",
    )
}

/// The direction named by the chains, and the amount in satoshis, checked against the bridge's limits.
pub fn check(
    bitcoin: model::Bitcoin,
    b: &Bridge,
    asset: &str,
    from: &str,
    to: &str,
    amount: &Amount,
) -> Result<(bool, i64), Problem> {
    let route = |detail| Problem::refused("route_not_found", "/destination_chain", detail);
    if asset != "btc" {
        return Err(route("The only asset is btc."));
    }
    let deposit = match (from, to) {
        (from, STELLAR) if from == bitcoin.chain() => true,
        (STELLAR, to) if to == bitcoin.chain() => false,
        _ => {
            return Err(route(&format!(
                "{} and Stellar testnet, in either direction.",
                bitcoin.name()
            )));
        }
    };
    let decimals = if deposit {
        BITCOIN_DECIMALS
    } else {
        STELLAR_DECIMALS
    };
    if amount.decimals != decimals {
        return Err(Problem::refused(
            "decimals_mismatch",
            "/amount/decimals",
            format!("Expected {decimals} decimals."),
        ));
    }
    let digits = whole_number(amount)?;
    let n: i64 = digits.parse().map_err(|_| above())?;
    let value = if deposit {
        n
    } else {
        n.checked_mul(SATS_PER_UNIT).ok_or_else(above)?
    };
    let (minimum, maximum) = if deposit {
        (sats(b.minimum_sats), sats(b.maximum_deposit_sats))
    } else {
        (smallest_withdrawal(b), sats(b.maximum_payout_sats))
    };
    if value < minimum {
        return Err(Problem::refused(
            "amount_below_minimum",
            "/amount/units",
            "Below the smallest transfer.",
        ));
    }
    if value > maximum {
        return Err(above());
    }
    Ok((deposit, value))
}

pub async fn quote(
    State(app): State<App>,
    body: Result<Json<QuoteRequest>, JsonRejection>,
) -> Result<Json<Value>, Problem> {
    let Json(q) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    if let Some(route) = routes::api::pick(&app, &q.asset)? {
        return routes::api::quote(&app, route, q).await.map(Json);
    }
    let b: Read<Bridge> = last(&app, "bridge").await?;
    let b = b.value;
    let (deposit, value) = check(
        app.config.bitcoin,
        &b,
        &q.asset,
        &q.source_chain,
        &q.destination_chain,
        &q.amount,
    )?;
    let fee = model::fee_sats(&b, value);
    let decimals = if deposit {
        STELLAR_DECIMALS
    } else {
        BITCOIN_DECIMALS
    };
    let whole = value / SATS_PER_UNIT * SATS_PER_UNIT;
    Ok(Json(json!({
        "asset": "btc",
        "direction": if deposit { "deposit" } else { "withdrawal" },
        "send": { "units": q.amount.units, "decimals": q.amount.decimals },
        "fee": amount(fee, decimals),
        "receive": amount((whole - fee).max(0), decimals),
        "estimated_seconds": estimate(&b),
    })))
}

pub async fn reserves(State(app): State<App>) -> Result<Json<Value>, Problem> {
    let mut report: Read<Value> = last(&app, "reserves").await?;
    // An old comparison is not shown as covered.
    if report.health() != "operational" {
        report.value["status"] = json!("unknown");
    }
    let mut data = vec![report.value];
    data.extend(routes::api::reserves(&app).await?);
    Ok(Json(json!({ "data": data })))
}
