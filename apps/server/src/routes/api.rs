//! What the public API says about the routes, and their transfers.

use std::sync::Arc;

use axum::Json;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;
use time::OffsetDateTime;
use toketoke_chains::scval;
use toketoke_chains::vault::{self, Kind};
use uuid::Uuid;

use super::{FeePlan, Least, Route, Snapshot, find, party};
use crate::App;
use crate::api::network::{self, Amount, QuoteRequest, Read};
use crate::api::problem::Problem;
use crate::api::transfers::{New, Request, Side, insert, invalid_address};
use crate::model::{Context, SELECT, STELLAR, STELLAR_DECIMALS, Transfer, public_id, rfc3339};

/// The route of `asset`, or `None` for Bitcoin, which answers for what is not known either when there are no routes.
pub fn pick<'a>(app: &'a App, asset: &str) -> Result<Option<&'a Arc<Route>>, Problem> {
    let routes = app.chains.routes();
    let route = find(routes, asset);
    if route.is_none() && asset != "btc" && !routes.is_empty() {
        let detail = "No route for this asset.";
        return Err(Problem::refused("route_not_found", "/asset", detail));
    }
    Ok(route)
}

pub type Reading = (Arc<Route>, Option<Read<Snapshot>>);

async fn reading(app: &App, route: &Route) -> Result<Read<Snapshot>, Problem> {
    network::last(app, &format!("route:{}", route.asset())).await
}

pub async fn readings(app: &App) -> Result<Vec<Reading>, Problem> {
    let mut all = Vec::new();
    for route in app.chains.routes() {
        // None until the worker read it for the first time.
        all.push((route.clone(), reading(app, route).await.ok()));
    }
    Ok(all)
}

fn now() -> u64 {
    u64::try_from(OffsetDateTime::now_utc().unix_timestamp()).unwrap_or(0)
}

/// A quote and the instructions of a transfer stay good this long, so a fee that rises within it counts already.
const QUOTE_SECONDS: u64 = 86_400;

/// The smallest fees as the gateway had them, or as the deployment names them before it was read.
fn plan(route: &Route, read: Option<&Read<Snapshot>>) -> FeePlan {
    let named = Least {
        min_in: route.deployment.rules.fee_min_in,
        min_out: route.deployment.rules.fee_min_out,
    };
    read.and_then(|r| r.value.fees).unwrap_or(FeePlan {
        current: named,
        next: named,
        from: 0,
    })
}

/// The smallest fee that somebody who is told now may pay.
fn told(plan: &FeePlan, deposit: bool) -> u64 {
    plan.most(now(), now() + QUOTE_SECONDS, deposit)
}

struct Direction {
    deposit: bool,
    status: &'static str,
    reason: Option<&'static str>,
    until: Option<u64>,
    /// Units.
    available: u64,
    maximum: u64,
    minimum: u64,
}

impl Direction {
    fn name(&self) -> &'static str {
        if self.deposit {
            "deposit"
        } else {
            "withdrawal"
        }
    }
}

fn direction(route: &Route, read: Option<&Read<Snapshot>>, deposit: bool) -> Direction {
    let rules = &route.deployment.rules;
    let mut until = None;
    let (status, reason) = match read {
        Some(read) if deposit && read.value.credits_stopped => ("stopped", Some("stopped")),
        Some(read) if !deposit && read.value.withdrawals_until > now() => {
            until = Some(read.value.withdrawals_until);
            ("stopped", Some("stopped"))
        }
        Some(read) if read.health() != "down" => {
            if read.value.funds < read.value.funds_needed {
                ("unavailable", Some("fee_account_low"))
            } else {
                ("open", None)
            }
        }
        _ => ("unavailable", Some("chain_unread")),
    };
    let available = match read {
        Some(read) if status == "open" && deposit => {
            read.value.available.min(rules.burst).min(rules.maximum)
        }
        // What the vault's bucket leaves is not read, it refills all the time.
        Some(read) if status == "open" => read.value.held.min(rules.maximum),
        _ => 0,
    };
    Direction {
        deposit,
        status,
        reason,
        until,
        available,
        maximum: rules.maximum,
        minimum: if deposit {
            rules.minimum
        } else {
            rules.smallest_withdrawal(told(&plan(route, read), false))
        },
    }
}

/// The two entries of `directions` in the status.
pub fn directions(route: &Route, read: Option<&Read<Snapshot>>) -> Vec<Value> {
    let decimals = route.deployment.decimals;
    [true, false]
        .map(|deposit| {
            let d = direction(route, read, deposit);
            let remaining = read
                .filter(|_| deposit)
                .map(|r| route.amount(r.value.remaining, decimals));
            json!({
                "asset": route.asset(),
                "direction": d.name(),
                "status": d.status,
                "since": null,
                "stopped_by": null,
                "until": d.until.and_then(network::time),
                "reason": d.reason,
                "available": route.amount(d.available, decimals),
                "maximum": route.amount(d.maximum, decimals),
                "total_remaining": remaining,
            })
        })
        .into()
}

/// Source and destination chain of a direction, and their decimals.
fn sides(route: &Route, deposit: bool) -> (&str, &str, u32, u32) {
    let d = &route.deployment;
    if deposit {
        (&d.chain, STELLAR, d.decimals, STELLAR_DECIMALS)
    } else {
        (STELLAR, &d.chain, STELLAR_DECIMALS, d.decimals)
    }
}

/// Until nothing can undo the deposit or the release, roughly: two epochs of Ethereum, 32 slots of Solana, a block of
/// Starknet, and the guardians. On their public test networks SOL took 17 to 27 seconds and STRK 19 to 30.
fn estimate(route: &Route) -> u32 {
    match route.deployment.kind {
        Kind::Ethereum => 1_200,
        Kind::Solana | Kind::Starknet => 60,
    }
}

/// The two entries of the route list.
pub fn routes(route: &Route, read: Option<&Read<Snapshot>>) -> Vec<Value> {
    let rules = &route.deployment.rules;
    let plan = plan(route, read);
    [true, false]
        .map(|deposit| {
            let d = direction(route, read, deposit);
            let (source, destination, from, to) = sides(route, deposit);
            json!({
                "asset": route.asset(),
                "direction": d.name(),
                "source_chain": source,
                "destination_chain": destination,
                "status": if d.status == "open" { "open" } else { "paused" },
                "reason": d.reason,
                "minimum": route.amount(d.minimum, from),
                "maximum": route.amount(d.maximum, from),
                "available": route.amount(d.available, from),
                "fee": {
                    "basis_points": basis_points(rules.fee_ppm),
                    "minimum": route.amount(plan.at(now(), deposit), to),
                    "next": plan.announced(now(), deposit).map(|(least, from)| {
                        json!({ "minimum": route.amount(least, to), "from": network::time(from) })
                    }),
                },
                "source_confirmations": 1,
                "destination_confirmations": 1,
                "estimated_seconds": estimate(route),
            })
        })
        .into()
}

/// Parts per million in hundredths of a percent, as a whole number where it is one.
pub(crate) fn basis_points(ppm: u64) -> Value {
    if ppm.is_multiple_of(100) {
        json!(ppm / 100)
    } else {
        // Exact: a rate is far below what a float holds without rounding.
        json!(u32::try_from(ppm).map(|p| f64::from(p) / 100.0).ok())
    }
}

/// The two entries of `vaults` in the status: which set of guardians a vault has, and what is about to change.
pub fn vault(route: &Route, read: Option<&Read<Snapshot>>) -> Option<Value> {
    let keys = read?.value.keys.as_ref()?;
    let pending = keys.change().map(|p| {
        let ready = if p.recovery {
            p.since.saturating_add(keys.delay)
        } else {
            p.since
        };
        json!({ "kind": if p.recovery { "recovery" } else { "guardians" }, "ready_at": network::time(ready) })
    });
    Some(json!({ "asset": route.asset(), "set": keys.set, "pending": pending }))
}

pub fn asset(route: &Route) -> Value {
    let d = &route.deployment;
    let coin = (!d.coin.is_empty()).then(|| format!("0x{}", d.coin));
    json!({
        "id": d.asset,
        "symbol": d.symbol,
        "name": d.name,
        "deployments": [
            { "chain": d.chain, "chain_name": d.chain_name, "kind": if coin.is_some() { "token" } else { "native" },
              "reference": coin, "contract": null, "decimals": d.decimals },
            { "chain": STELLAR, "chain_name": "Stellar testnet", "kind": "stellar_asset",
              "reference": d.token_asset, "contract": d.contracts.token, "decimals": STELLAR_DECIMALS },
        ],
    })
}

/// The direction named by the chains, and the amount in units, checked against the rules.
fn check(
    route: &Route,
    read: Option<&Read<Snapshot>>,
    from: &str,
    to: &str,
    amount: &Amount,
) -> Result<(bool, u64), Problem> {
    let d = &route.deployment;
    let deposit = match (from, to) {
        (from, STELLAR) if from == d.chain => true,
        (STELLAR, to) if to == d.chain => false,
        _ => {
            let detail = format!("{} and Stellar testnet, in either direction.", d.chain_name);
            return Err(Problem::refused(
                "route_not_found",
                "/destination_chain",
                detail,
            ));
        }
    };
    let decimals = sides(route, deposit).2;
    if amount.decimals != decimals {
        return Err(Problem::refused(
            "decimals_mismatch",
            "/amount/decimals",
            format!("Expected {decimals} decimals."),
        ));
    }
    let n: u128 = network::whole_number(amount)?
        .parse()
        .map_err(|_| network::above())?;
    let factor = if deposit { route.factor() } else { 1 };
    if !n.is_multiple_of(factor) {
        return Err(Problem::refused(
            "decimals_mismatch",
            "/amount/units",
            "The token has 7 decimals: nothing smaller can be moved.",
        ));
    }
    let units = u64::try_from(n / factor).map_err(|_| network::above())?;
    // The limits are those of the deployment, and the smallest fee is the gateway's.
    let rules = &route.deployment.rules;
    let minimum = if deposit {
        rules.minimum
    } else {
        rules.smallest_withdrawal(told(&plan(route, read), false))
    };
    if units < minimum {
        return Err(Problem::refused(
            "amount_below_minimum",
            "/amount/units",
            "Below the smallest transfer.",
        ));
    }
    if units > rules.maximum {
        return Err(network::above());
    }
    Ok((deposit, units))
}

pub async fn quote(app: &App, route: &Route, q: QuoteRequest) -> Result<Value, Problem> {
    let read = reading(app, route).await.ok();
    let read = read.as_ref();
    let (from, to) = (&q.source_chain, &q.destination_chain);
    let (deposit, units) = check(route, read, from, to, &q.amount)?;
    let fee = route
        .deployment
        .rules
        .fee(units, told(&plan(route, read), deposit));
    let decimals = sides(route, deposit).3;
    let mut quote = json!({
        "asset": route.asset(),
        "direction": if deposit { "deposit" } else { "withdrawal" },
        "send": { "units": q.amount.units, "decimals": q.amount.decimals },
        "fee": route.amount(fee, decimals),
        "receive": route.amount(units.saturating_sub(fee), decimals),
        "estimated_seconds": estimate(route),
    });
    if !deposit {
        // What the call of `withdraw` allows at most, in units of the token.
        quote["max_fee"] = route.amount(fee, STELLAR_DECIMALS);
    }
    Ok(quote)
}

/// A memo is 64 bits written as a decimal number: no sign, no leading zero, nothing around it.
fn memo_of(text: &str) -> Option<u64> {
    let canonical =
        text.bytes().all(|c| c.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    text.parse().ok().filter(|_| canonical)
}

/// Where a deposit goes: the account or contract, and the memo of a shared account. An `M...` recipient is its account
/// with its memo.
fn to_and_memo(r: &Request) -> Result<(String, Option<u64>), Problem> {
    let refused = |pointer, detail: &str| Problem::refused("invalid_request", pointer, detail);
    let memo = r
        .memo
        .as_deref()
        .map(|m| {
            memo_of(m)
                .ok_or_else(|| refused("/memo", "A whole number of 64 bits, written plainly."))
        })
        .transpose()?;
    match stellar_strkey::Strkey::from_string(&r.recipient) {
        Ok(stellar_strkey::Strkey::MuxedAccountEd25519(muxed)) => {
            if memo.is_some() {
                return Err(refused("/memo", "An M address has its memo in it."));
            }
            let account = stellar_strkey::ed25519::PublicKey(muxed.ed25519).to_string();
            Ok((account.as_str().to_owned(), Some(muxed.id)))
        }
        Ok(stellar_strkey::Strkey::Contract(_)) if memo.is_some() => {
            Err(refused("/memo", "Only a classic account takes a memo."))
        }
        _ => Ok((r.recipient.clone(), memo)),
    }
}

/// Stores a new transfer of a route with its instructions.
pub(crate) async fn create(
    app: &App,
    route: &Route,
    r: &Request,
    id: Uuid,
    key: String,
    hash: Vec<u8>,
) -> Result<(), Problem> {
    // No instructions are handed out while the chains cannot be read.
    let read = reading(app, route).await?.recent()?;
    let (from, to) = (&r.source_chain, &r.destination_chain);
    let (deposit, units) = check(route, Some(&read), from, to, &r.amount)?;
    let state = direction(route, Some(&read), deposit);
    if state.status != "open" {
        let detail = "This direction does not work right now, see the status.";
        return Err(Problem::refused("route_paused", "", detail));
    }
    let least = told(&plan(route, Some(&read)), deposit);
    let fee = route.deployment.rules.fee(units, least);
    let int = |n: u64| i64::try_from(n).map_err(Problem::internal);
    let new = New {
        id,
        key,
        hash,
        sats: int(units)?,
        fee: int(fee)?,
        stellar: if deposit {
            to_and_memo(r)?.0
        } else {
            r.sender.clone().unwrap_or_default()
        },
    };
    if deposit {
        create_deposit(app, route, r, &new).await
    } else {
        if r.refund_address.is_some() || r.memo.is_some() {
            return Err(Problem::invalid(
                "A withdrawal has no refund_address and no memo.",
            ));
        }
        create_withdrawal(app, route, r, &new, units, fee).await
    }
}

async fn create_deposit(app: &App, route: &Route, r: &Request, new: &New) -> Result<(), Problem> {
    if r.sender.is_some() {
        return Err(Problem::invalid("A deposit has no sender."));
    }
    let (recipient, memo) = to_and_memo(r)?;
    let to = party(&recipient)
        .ok_or_else(|| invalid_address("/recipient", "A Stellar account or contract address."))?;
    let wanted = || {
        let wanted = format!("A {} address of yours.", route.deployment.chain_name);
        invalid_address("/refund_address", &wanted)
    };
    let refund_address = r.refund_address.as_deref().ok_or_else(wanted)?;
    let refund = route
        .courier
        .parse_address(refund_address)
        .filter(|a| *a != [0; 32] && *a != route.courier.route().vault)
        .ok_or_else(wanted)?;
    let salt: i64 = sqlx::query_scalar("SELECT nextval('deposit_salt')")
        .fetch_one(&app.db)
        .await?;
    let salt32 = u32::try_from(salt).map_err(Problem::internal)?;
    let inner = route.courier.route().inner(salt32, &to, memo);
    let commit = vault::refundable(&inner, &refund);
    let address = route
        .courier
        .show_address(&route.courier.deposit_address(&commit));
    let mut tx = app.db.begin().await?;
    sqlx::query(
        "INSERT INTO route_addresses (asset, commit, address, recipient, salt, refund, refund_address, inner_commit, memo) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(address)
    .bind(&recipient)
    .bind(salt)
    .bind(refund.as_slice())
    .bind(refund_address)
    .bind(inner.as_slice())
    .bind(memo.map(|m| m.to_string()))
    .execute(&mut *tx)
    .await?;
    let side = Side {
        direction: "deposit",
        asset: route.asset(),
        commit: Some(&commit),
        ..Side::default()
    };
    insert(&mut tx, new, side).await?;
    tx.commit().await?;
    Ok(())
}

async fn create_withdrawal(
    app: &App,
    route: &Route,
    r: &Request,
    new: &New,
    units: u64,
    fee: u64,
) -> Result<(), Problem> {
    let sender = r
        .sender
        .as_deref()
        .filter(|s| party(s).is_some())
        .ok_or_else(|| invalid_address("/sender", "The Stellar account that signs the request."))?;
    let recipient = route
        .courier
        .parse_address(&r.recipient)
        .filter(|a| *a != [0; 32] && *a != route.courier.route().vault)
        .ok_or_else(|| {
            let wanted = format!("A {} address.", route.deployment.chain_name);
            invalid_address("/recipient", &wanted)
        })?;
    match route.courier.accepts(&recipient).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(Problem::refused(
                "recipient_cannot_receive",
                "/recipient",
                "The vault can never pay this address. It is a program or contract that takes no coins.",
            ));
        }
        // A help and not a rule of the bridge, so a server that does not answer stops nobody.
        Err(error) => tracing::debug!(?error, "could not ask whether the recipient takes coins"),
    }
    let salt: [u8; 32] = Sha256::digest(public_id("tr", new.id).as_bytes()).into();
    let withdrawal = app.chains.withdrawal_id(sender, &salt)?;
    let values = [
        ("owner", scval::address(sender)),
        ("salt", scval::bytes(&salt)),
        ("units", Ok(scval::i128(i128::from(units)))),
        ("recipient", scval::bytes(&recipient)),
        ("max_fee", Ok(scval::i128(i128::from(fee)))),
    ];
    let mut arguments = Vec::new();
    for (name, value) in values {
        let value = xdr(&value.map_err(Problem::internal)?)?;
        arguments.push(json!({ "name": name, "value": value }));
    }
    let external = route.courier.show_address(&recipient);
    let mut tx = app.db.begin().await?;
    let side = Side {
        direction: "withdrawal",
        asset: route.asset(),
        external: Some(&external),
        withdrawal: Some(&withdrawal),
        arguments: Some(json!(arguments)),
        ..Side::default()
    };
    insert(&mut tx, new, side).await?;
    tx.commit().await?;
    Ok(())
}

fn xdr(value: &stellar_xdr::ScVal) -> Result<String, Problem> {
    use stellar_xdr::{Limits, WriteXdr};
    value
        .to_xdr_base64(Limits::none())
        .map_err(Problem::internal)
}

/// The vault against the tokens, for every route that was read.
pub async fn reserves(app: &App) -> Result<Vec<Value>, Problem> {
    let mut all = Vec::new();
    for (route, read) in readings(app).await? {
        let Some(read) = read else { continue };
        let s = &read.value;
        let due = s.issued.saturating_add(s.coming).saturating_add(s.leaving);
        let status = if read.health() != "operational" {
            "unknown"
        } else if s.held >= due {
            "covered"
        } else {
            "short"
        };
        let d = &route.deployment;
        let external = |n: u64| route.amount(n, d.decimals);
        let at = rfc3339(read.observed_at);
        all.push(json!({
            "asset": d.asset,
            "external_chain": d.chain,
            "status": status,
            "locked": { "amount": external(s.held), "height": s.height, "observed_at": at,
                        "addresses": [d.vault_address] },
            "issued": { "amount": route.amount(s.issued, STELLAR_DECIMALS), "height": s.ledger, "observed_at": at,
                        "contract": d.contracts.token },
            "in_transit": { "deposits": external(s.coming), "withdrawals": external(s.leaving) },
        }));
    }
    Ok(all)
}

/// Only what is stored: a network is not asked about a transaction nobody knows here.
pub async fn lookup(
    app: &App,
    route: &Route,
    chain: String,
    hash: String,
    context: Context,
) -> Result<Json<Value>, Problem> {
    if hash.is_empty() || hash.len() > 100 || !hash.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err(Problem::invalid("That is not a transaction id."));
    }
    let rows: Vec<Transfer> = sqlx::query_as(AssertSqlSafe(format!(
        "{SELECT} WHERE t.asset = $2 AND ((t.source_tx = $1 AND t.direction = 'deposit') \
         OR (t.dest_tx = $1 AND t.direction = 'withdrawal')) ORDER BY t.id DESC LIMIT 100"
    )))
    .bind(hash.as_bytes())
    .bind(route.asset())
    .fetch_all(&app.db)
    .await?;
    let height = reading(app, route).await?.value.height;
    Ok(Json(json!({
        "chain": chain,
        "hash": hash,
        "result": if rows.is_empty() { "not_seen" } else { "tracked" },
        "transfers": rows.iter().map(|t| context.view(t)).collect::<Vec<_>>(),
        "chain_height": height,
        "checked_at": rfc3339(OffsetDateTime::now_utc()),
    })))
}
