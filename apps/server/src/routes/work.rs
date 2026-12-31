//! One pass of one route: read the network, the gateway and the database, work out what is missing and do it. A
//! pass can be killed anywhere and run again.

use sqlx::PgConnection;
use toketoke_chains::vault::{Call, Deposit, Release, Signature};
use uuid::Uuid;

use super::{Current, Route, Snapshot, tx};
use crate::App;
use crate::chain::{self, Attestation, Burned, GatewayEvent, Issuer};
use crate::model;
use crate::work::state::{self, Change};
use crate::work::submit::{self, Submitted};

/// Addresses asked about in one pass: those made within a day, and older ones that were not asked about lately.
const NEW_PER_PASS: i64 = 200;
const OLD_PER_PASS: i64 = 100;
const OLD_EVERY_MINUTES: i32 = 10;
/// Deposits and withdrawals brought up to date in one pass, the longest unvisited first.
const PER_PASS: i64 = 50;
/// Items on their way that are asked about when the vault seems to hold too little.
const RECOUNTED: usize = 100;
/// An attestation that expires sooner may be too late by the time it is in a ledger.
const MARGIN_SECONDS: i64 = 60;

pub async fn pass(app: &App, route: &Route) -> anyhow::Result<()> {
    route.checked().await?;
    // One part that cannot be done must not hide the others.
    let mut results = vec![
        snapshot(app, route).await,
        tx::follow(app, route).await,
        events(app, route).await,
    ];
    // A route has one transaction on its way at a time. Sweeps and releases take turns, so that many small deposits
    // do not hold up the withdrawals, nor the other way around.
    let releases_first = tx::last_was_a_sweep(app, route).await?;
    if releases_first {
        results.push(releases(app, route).await);
    }
    results.push(addresses(app, route).await);
    results.push(deposits(app, route).await);
    results.push(credits(app, route).await);
    results.push(requests(app, route).await);
    if !releases_first {
        results.push(releases(app, route).await);
    }
    results.into_iter().collect()
}

/// Ids and units, what was worked on last first.
type OnTheWay = Vec<(Vec<u8>, i64)>;

async fn on_the_way(app: &App, route: &Route) -> sqlx::Result<(OnTheWay, OnTheWay)> {
    let deposits = sqlx::query_as(
        "SELECT id, units FROM route_deposits WHERE asset = $1 AND state = 'open' ORDER BY looked_at DESC NULLS LAST",
    );
    let withdrawals = sqlx::query_as(
        "SELECT id, units FROM route_withdrawals WHERE asset = $1 AND state = 'open' ORDER BY looked_at DESC NULLS LAST",
    );
    Ok((
        deposits.bind(route.asset()).fetch_all(&app.db).await?,
        withdrawals.bind(route.asset()).fetch_all(&app.db).await?,
    ))
}

/// Coins in the vault, tokens, and what is on its way in and out, so that they can be compared although they are
/// read one after the other.
async fn books(app: &App, route: &Route) -> anyhow::Result<(u64, Issuer, u64, u64)> {
    let c = &route.deployment.contracts;
    // The coins last: whatever the others count is in the vault by then.
    let (deposits, withdrawals) = on_the_way(app, route).await?;
    let issuer = app.chains.issuer(&c.issuer).await?;
    let held = route.courier.held().await?;
    let sum = |items: &OnTheWay| items.iter().map(|(_, units)| units).sum::<i64>();
    let (mut coming, mut leaving) = (sum(&deposits), sum(&withdrawals));
    if held
        < issuer
            .issued
            .saturating_add(u64::try_from(coming + leaving)?)
    {
        // Something may have ended meanwhile and count twice: a deposit whose tokens exist, or a withdrawal whose
        // coins are gone.
        for (id, units) in deposits.iter().take(RECOUNTED) {
            let id = model::bytes32(id);
            if app.chains.gateway_credited(&c.gateway, &id).await? {
                coming -= units;
            }
        }
        for (id, units) in withdrawals.iter().take(RECOUNTED) {
            if route.courier.released(&model::bytes32(id)).await? {
                leaving -= units;
            }
        }
    }
    Ok((
        held,
        issuer,
        u64::try_from(coming)?,
        u64::try_from(leaving)?,
    ))
}

async fn snapshot(app: &App, route: &Route) -> anyhow::Result<()> {
    let c = &route.deployment.contracts;
    let (height, time) = route.courier.tip().await?;
    let (funds, funds_needed) = route.courier.funds().await?;
    if funds < funds_needed {
        let account = route.courier.account();
        tracing::warn!(asset = route.asset(), %account, "our account needs funds");
    }
    let current = async |registry: &str| {
        let set = app.chains.current_set(registry).await?;
        let threshold = app.chains.guardian_set(registry, set).await?.threshold;
        Ok::<_, chain::ChainError>(Current { set, threshold })
    };
    let (held, issuer, coming, leaving) = books(app, route).await?;
    let stops = app.chains.gateway_stops(&c.gateway).await?;
    let snapshot = Snapshot {
        height,
        time,
        held,
        issued: issuer.issued,
        coming,
        leaving,
        available: issuer.available,
        remaining: issuer.remaining,
        credits_stopped: stops.credits,
        withdrawals_until: stops.withdrawals_until,
        funds,
        funds_needed,
        operators: current(&c.operators).await?,
        cosigners: current(&c.cosigners).await?,
    };
    sqlx::query(
        "INSERT INTO snapshots (name, value) VALUES ($1, $2) \
         ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, observed_at = now()",
    )
    .bind(format!("route:{}", route.asset()))
    .bind(sqlx::types::Json(snapshot))
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn cursor(app: &App, name: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT value FROM cursors WHERE name = $1")
        .bind(name)
        .fetch_optional(&app.db)
        .await
}

/// Moved only after everything before it is stored. Reading something again changes nothing.
async fn keep_cursor(app: &App, name: &str, value: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO cursors (name, value) VALUES ($1, $2) ON CONFLICT (name) DO UPDATE SET value = $2",
    )
    .bind(name)
    .bind(value)
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn events(app: &App, route: &Route) -> anyhow::Result<()> {
    let name = format!("route-events:{}", route.asset());
    let since = cursor(app, &name).await?;
    let gateway = &route.deployment.contracts.gateway;
    let (events, next) = app.chains.gateway_events(gateway, since.as_deref()).await?;
    for event in events {
        match event {
            GatewayEvent::Credited { id, tx } => {
                sqlx::query(
                    "UPDATE transfers SET dest_tx = COALESCE(dest_tx, $3) WHERE id = \
                     (SELECT transfer_id FROM route_deposits WHERE asset = $1 AND id = $2)",
                )
                .bind(route.asset())
                .bind(id.as_slice())
                .bind(tx.as_slice())
                .execute(&app.db)
                .await?;
            }
            GatewayEvent::Withdrawn { id, tx } => {
                if let Some(burned) = app.chains.gateway_withdrawal(gateway, &id).await? {
                    let transfer = record_withdrawal(app, route, &id, &burned).await?;
                    sqlx::query(
                        "UPDATE transfers SET source_tx = COALESCE(source_tx, $2) WHERE id = $1",
                    )
                    .bind(transfer)
                    .bind(tx.as_slice())
                    .execute(&app.db)
                    .await?;
                }
            }
        }
    }
    keep_cursor(app, &name, &next).await?;
    Ok(())
}

/// A transfer that nobody announced, the client 0 of the watcher.
struct Unannounced<'a> {
    route: &'a Route,
    key: String,
    direction: &'a str,
    units: i64,
    stellar: &'a str,
}

async fn insert(db: &mut PgConnection, new: Unannounced<'_>) -> sqlx::Result<Uuid> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, source_chain_name, asset) \
         VALUES ($1, 0, $2, ''::bytea, $3, 'awaiting_funds', $4, 0, $5, $6, $7)",
    )
    .bind(id)
    .bind(new.key)
    .bind(new.direction)
    .bind(new.units)
    .bind(new.stellar)
    .bind(if new.direction == "deposit" {
        new.route.asset()
    } else {
        "stellar"
    })
    .bind(new.route.asset())
    .execute(&mut *db)
    .await?;
    let detail = "Seen on a chain without a request here.";
    state::record(db, id, 1, "awaiting_funds", None, None, detail, None).await?;
    Ok(id)
}

/// The transfer of a withdrawal, made here when the wallet called the gateway without asking us first.
async fn record_withdrawal(
    app: &App,
    route: &Route,
    id: &[u8; 32],
    burned: &Burned,
) -> anyhow::Result<Uuid> {
    let units = i64::try_from(burned.units)?;
    let fee = i64::try_from(burned.fee)?;
    let gross = units.saturating_add(fee);
    let recipient = route.courier.show_address(&burned.recipient);
    let mut db = app.db.begin().await?;
    // Two workers that find it together: the second waits here and reads what the first made.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(hex::encode(id))
        .execute(&mut *db)
        .await?;
    let known: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM transfers WHERE withdrawal_id = $1 AND asset = $2")
            .bind(id.as_slice())
            .bind(route.asset())
            .fetch_optional(&mut *db)
            .await?;
    let transfer = if let Some(transfer) = known {
        transfer
    } else {
        let new = Unannounced {
            route,
            key: format!("stellar:{}:{}", route.asset(), hex::encode(id)),
            direction: "withdrawal",
            units: gross,
            stellar: &burned.owner,
        };
        let transfer = insert(&mut db, new).await?;
        sqlx::query("UPDATE transfers SET withdrawal_id = $2, message_id = $2 WHERE id = $1")
            .bind(transfer)
            .bind(id.as_slice())
            .execute(&mut *db)
            .await?;
        transfer
    };
    let stored = sqlx::query(
        "INSERT INTO route_withdrawals (asset, id, recipient, units, transfer_id) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .bind(burned.recipient.as_slice())
    .bind(units)
    .bind(transfer)
    .execute(&mut *db)
    .await?;
    if stored.rows_affected() == 1 {
        let change = Change {
            status: "authorizing",
            step: Some("signing"),
            detail: "The tokens are burned, guardians sign the release.",
            sent: Some(gross),
            fee: Some(fee),
            external_address: Some(&recipient),
            message_id: Some(id.to_vec()),
            ..Change::default()
        };
        state::apply(&mut db, transfer, change).await?;
    }
    db.commit().await?;
    Ok(transfer)
}

/// Looks at the deposit addresses and has the vault take what waits at them.
async fn addresses(app: &App, route: &Route) -> anyhow::Result<()> {
    // One address that is paid again and again goes behind those that had no turn yet.
    let due: Vec<(Vec<u8>, i32)> = sqlx::query_as(
        "(SELECT commit, seen FROM route_addresses WHERE asset = $1 AND created_at > now() - interval '1 day' \
          ORDER BY looked_at NULLS FIRST, seen, created_at LIMIT $2) UNION ALL \
         (SELECT commit, seen FROM route_addresses WHERE asset = $1 AND created_at <= now() - interval '1 day' \
          AND (looked_at IS NULL OR looked_at < now() - $4 * interval '1 minute') \
          ORDER BY looked_at NULLS FIRST, seen, created_at LIMIT $3)",
    )
    .bind(route.asset())
    .bind(NEW_PER_PASS)
    .bind(OLD_PER_PASS)
    .bind(OLD_EVERY_MINUTES)
    .fetch_all(&app.db)
    .await?;
    if due.is_empty() {
        return Ok(());
    }
    let commits: Vec<[u8; 32]> = due.iter().map(|(c, _)| model::bytes32(c)).collect();
    look(app, route, &commits, "now()").await?;
    let waiting = route.courier.waiting(&commits).await?;
    let mut failed = None;
    for ((commit, (_, seen)), units) in commits.iter().zip(&due).zip(waiting) {
        if units < route.deployment.rules.minimum {
            continue;
        }
        if let Err(error) = sweep(app, route, commit, u32::try_from(*seen)?).await {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// `when` is `now()`, or `NULL` for an address that should be asked about again at once.
async fn look(app: &App, route: &Route, commits: &[[u8; 32]], when: &str) -> sqlx::Result<()> {
    let commits: Vec<&[u8]> = commits.iter().map(<[u8; 32]>::as_slice).collect();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE route_addresses SET looked_at = {when} WHERE asset = $1 AND commit = ANY($2)"
    )))
    .bind(route.asset())
    .bind(commits)
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn sweep(app: &App, route: &Route, commit: &[u8; 32], known: u32) -> anyhow::Result<()> {
    look(app, route, &[*commit], "NULL").await?;
    let waiting: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transfers t WHERE asset = $1 AND route_commit = $2 AND direction = 'deposit' \
         AND NOT EXISTS (SELECT 1 FROM route_deposits d WHERE d.transfer_id = t.id)",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .fetch_all(&app.db)
    .await?;
    for transfer in waiting {
        let mut db = app.db.begin().await?;
        let change = Change {
            status: "confirming",
            step: Some("confirming"),
            detail: "Coins are at the address, the vault takes them.",
            ..Change::default()
        };
        state::apply(&mut db, transfer, change).await?;
        db.commit().await?;
    }
    let purpose = tx::sweep_of(commit, known);
    let call = Call::Sweep {
        commit: *commit,
        known,
    };
    tx::carry(app, route, &purpose, &call).await?;
    Ok(())
}

/// Stores what the vault took, once nothing can undo it. Where a deposit can only be found by its address, the new
/// addresses are asked about, and older ones after they had their turn in `addresses`.
async fn deposits(app: &App, route: &Route) -> anyhow::Result<()> {
    let known: Vec<(Vec<u8>, i32)> = sqlx::query_as(
        "SELECT commit, seen FROM route_addresses WHERE asset = $1 AND (created_at > now() - interval '1 day' \
         OR looked_at IS NULL OR looked_at > now() - interval '1 minute')",
    )
    .bind(route.asset())
    .fetch_all(&app.db)
    .await?;
    let known = known
        .iter()
        .map(|(c, seen)| Ok((model::bytes32(c), u32::try_from(*seen)?)))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let name = format!("route-deposits:{}", route.asset());
    let since = cursor(app, &name).await?;
    let (found, next) = route.courier.deposits(&known, since.as_deref()).await?;
    for deposit in found {
        store(app, route, &deposit).await?;
    }
    keep_cursor(app, &name, &next).await?;
    Ok(())
}

/// A deposit goes to the transfer that waits at its address. A second or third one makes its own.
async fn store(app: &App, route: &Route, d: &Deposit) -> anyhow::Result<()> {
    let units = i64::try_from(d.units)?;
    let fee = i64::try_from(route.deployment.rules.fee(d.units).min(d.units))?;
    let mut db = app.db.begin().await?;
    // The lock on the address makes one worker at a time store its deposits.
    let address: Option<(String, i32)> = sqlx::query_as(
        "SELECT recipient, seen FROM route_addresses WHERE asset = $1 AND commit = $2 FOR UPDATE",
    )
    .bind(route.asset())
    .bind(d.commit.as_slice())
    .fetch_optional(&mut *db)
    .await?;
    let Some((recipient, seen)) = address else {
        return Ok(());
    };
    let stored: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM route_deposits WHERE asset = $1 AND id = $2)",
    )
    .bind(route.asset())
    .bind(d.id.as_slice())
    .fetch_one(&mut *db)
    .await?;
    if stored {
        return Ok(());
    }
    let waiting: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transfers t WHERE asset = $1 AND route_commit = $2 AND direction = 'deposit' \
         AND NOT EXISTS (SELECT 1 FROM route_deposits d WHERE d.transfer_id = t.id) ORDER BY id LIMIT 1",
    )
    .bind(route.asset())
    .bind(d.commit.as_slice())
    .fetch_optional(&mut *db)
    .await?;
    let transfer = if let Some(transfer) = waiting {
        transfer
    } else {
        let new = Unannounced {
            route,
            key: format!("{}:{}", route.asset(), hex::encode(d.id)),
            direction: "deposit",
            units,
            stellar: &recipient,
        };
        let transfer = insert(&mut db, new).await?;
        sqlx::query("UPDATE transfers SET route_commit = $2 WHERE id = $1")
            .bind(transfer)
            .bind(d.commit.as_slice())
            .execute(&mut *db)
            .await?;
        transfer
    };
    let change = Change {
        status: "authorizing",
        step: Some("attesting"),
        detail: "The vault took the coins, guardians attest the deposit.",
        sent: Some(units),
        fee: Some(fee),
        message_id: Some(d.id.to_vec()),
        ..Change::default()
    };
    state::apply(&mut db, transfer, change).await?;
    // The id of a transaction as its network writes it. If the courier cannot name it, it was most likely ours.
    let tx = if d.tx.is_empty() {
        let purpose = tx::sweep_of(&d.commit, u32::try_from(seen)?);
        tx::done_by(app, route, &purpose).await?.unwrap_or_default()
    } else {
        d.tx.clone()
    };
    sqlx::query("UPDATE transfers SET source_tx = NULLIF($2, ''::bytea) WHERE id = $1")
        .bind(transfer)
        .bind(tx.as_bytes())
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "INSERT INTO route_deposits (asset, id, commit, units, tx, transfer_id) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(route.asset())
    .bind(d.id.as_slice())
    .bind(d.commit.as_slice())
    .bind(units)
    .bind(&tx)
    .bind(transfer)
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE route_addresses SET seen = seen + 1 WHERE asset = $1 AND commit = $2")
        .bind(route.asset())
        .bind(d.commit.as_slice())
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Open {
    id: Vec<u8>,
    units: i64,
    transfer_id: Uuid,
    recipient: String,
}

async fn credits(app: &App, route: &Route) -> anyhow::Result<()> {
    let open: Vec<Open> = sqlx::query_as(
        "SELECT d.id, d.units, d.transfer_id, a.recipient FROM route_deposits d \
         JOIN route_addresses a ON a.asset = d.asset AND a.commit = d.commit \
         WHERE d.asset = $1 AND d.state = 'open' ORDER BY d.looked_at NULLS FIRST, d.first_seen LIMIT $2",
    )
    .bind(route.asset())
    .bind(PER_PASS)
    .fetch_all(&app.db)
    .await?;
    if open.is_empty() {
        return Ok(());
    }
    let c = &route.deployment.contracts;
    let mut gate = Gate {
        stopped: app.chains.gateway_stops(&c.gateway).await?.credits,
        available: app.chains.issuer(&c.issuer).await?.available,
    };
    let mut failed = None;
    for deposit in open {
        sqlx::query("UPDATE route_deposits SET looked_at = now() WHERE asset = $1 AND id = $2")
            .bind(route.asset())
            .bind(&deposit.id)
            .execute(&app.db)
            .await?;
        if let Err(error) = credit(app, route, &deposit, &mut gate).await {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// What the contracts let through in this pass.
struct Gate {
    stopped: bool,
    /// Tokens that can still be made, without those that this pass asked for.
    available: u64,
}

/// Moves one deposit towards its tokens.
async fn credit(app: &App, route: &Route, d: &Open, gate: &mut Gate) -> anyhow::Result<()> {
    let c = &route.deployment.contracts;
    let id = model::bytes32(&d.id);
    let purpose = format!("route-credit:{}:{}", route.asset(), hex::encode(id));
    if app.chains.gateway_credited(&c.gateway, &id).await? {
        let tx = submit::applied(app, &purpose).await?;
        return credited(app, route, d, tx).await;
    }
    let holder = app
        .chains
        .holder(&d.recipient, &route.deployment.token_asset)
        .await?;
    if !holder.exists {
        let detail = "The account does not exist yet.";
        return wait(app, d, "action_required", "account_missing", detail).await;
    }
    if !holder.trusts_token {
        let detail = "The account does not accept the token yet.";
        return wait(app, d, "action_required", "trustline_missing", detail).await;
    }
    if gate.stopped {
        return wait(app, d, "on_hold", "stopped", "Deposits are stopped.").await;
    }
    let units = u64::try_from(d.units)?;
    if gate.available < units {
        let detail = "Waiting for room under the limit of new tokens.";
        return wait(app, d, "on_hold", "limit_reached", detail).await;
    }
    let operators = quorum(app, route, &id, false).await?;
    let cosigners = quorum(app, route, &id, true).await?;
    let (Some(operators), Some(cosigners)) = (operators, cosigners) else {
        let mut db = app.db.begin().await?;
        let change = Change {
            status: "authorizing",
            step: Some("attesting"),
            detail: "The vault took the coins, guardians attest the deposit.",
            ..Change::default()
        };
        state::apply(&mut db, d.transfer_id, change).await?;
        db.commit().await?;
        return Ok(());
    };
    let call = chain::Call::RouteCredit {
        gateway: c.gateway.clone(),
        id,
        to: d.recipient.clone(),
        units,
        operators,
        cosigners,
    };
    gate.available -= units;
    match submit::call(app, &purpose, &call).await? {
        Submitted::Applied(hash) => credited(app, route, d, Some(hash.to_vec())).await,
        Submitted::Nothing => Ok(()),
        Submitted::Pending => {
            let sent: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM chain_txs WHERE purpose = $1 AND state = 'open')",
            )
            .bind(&purpose)
            .fetch_one(&app.db)
            .await?;
            if sent {
                wait_step(
                    app,
                    d.transfer_id,
                    "settling",
                    "issuing",
                    "Sent to the gateway.",
                )
                .await?;
            }
            Ok(())
        }
    }
}

/// A quorum of one group whose signatures name the same set and expiry, if one is there.
async fn quorum(
    app: &App,
    route: &Route,
    id: &[u8; 32],
    cosigner: bool,
) -> anyhow::Result<Option<Attestation>> {
    let c = &route.deployment.contracts;
    let registry = if cosigner { &c.cosigners } else { &c.operators };
    let rows: Vec<(i64, i64, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT guardian_set, expiry, key, signature FROM route_attestations \
         WHERE asset = $1 AND id = $2 AND cosigner = $3 AND expiry > $4 \
         ORDER BY guardian_set DESC, expiry DESC, key",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .bind(cosigner)
    .bind(time::OffsetDateTime::now_utc().unix_timestamp() + MARGIN_SECONDS)
    .fetch_all(&app.db)
    .await?;
    for same in rows.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let version = u32::try_from(same[0].0)?;
        let set = app.chains.guardian_set(registry, version).await?;
        let signatures: Vec<(u32, [u8; 64])> = (0u32..)
            .zip(&set.keys)
            .filter(|(index, _)| set.revoked & (1 << index) == 0)
            .filter_map(|(index, key)| {
                let row = same.iter().find(|row| row.2 == key.as_slice())?;
                Some((index, <[u8; 64]>::try_from(row.3.as_slice()).ok()?))
            })
            .take(usize::try_from(set.threshold)?)
            .collect();
        if signatures.len() == usize::try_from(set.threshold)? {
            return Ok(Some(Attestation {
                guardian_set: version,
                expiry: u64::try_from(same[0].1)?,
                signatures,
            }));
        }
    }
    Ok(None)
}

async fn wait(app: &App, d: &Open, status: &str, reason: &str, detail: &str) -> anyhow::Result<()> {
    let change = Change {
        status,
        reason: Some(reason),
        detail,
        ..Change::default()
    };
    let mut db = app.db.begin().await?;
    state::apply(&mut db, d.transfer_id, change).await?;
    db.commit().await?;
    Ok(())
}

async fn wait_step(
    app: &App,
    transfer: Uuid,
    status: &str,
    step: &str,
    detail: &str,
) -> anyhow::Result<()> {
    let change = Change {
        status,
        step: Some(step),
        detail,
        ..Change::default()
    };
    let mut db = app.db.begin().await?;
    state::apply(&mut db, transfer, change).await?;
    db.commit().await?;
    Ok(())
}

async fn credited(app: &App, route: &Route, d: &Open, tx: Option<Vec<u8>>) -> anyhow::Result<()> {
    let mut db = app.db.begin().await?;
    let (sent, fee): (Option<i64>, i64) =
        sqlx::query_as("SELECT sent, fee FROM transfers WHERE id = $1")
            .bind(d.transfer_id)
            .fetch_one(&mut *db)
            .await?;
    let change = Change {
        status: "completed",
        detail: "The tokens are delivered.",
        received: Some(sent.unwrap_or(d.units) - fee),
        dest_tx: tx,
        ..Change::default()
    };
    state::apply(&mut db, d.transfer_id, change).await?;
    sqlx::query("UPDATE route_deposits SET state = 'credited' WHERE asset = $1 AND id = $2")
        .bind(route.asset())
        .bind(&d.id)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    Ok(())
}

/// Withdrawals that were announced here and whose event has not been seen.
async fn requests(app: &App, route: &Route) -> anyhow::Result<()> {
    let waiting: Vec<(Uuid, Vec<u8>, bool)> = sqlx::query_as(
        "SELECT id, withdrawal_id, COALESCE(expires_at < now(), false) FROM transfers \
         WHERE asset = $1 AND direction = 'withdrawal' AND status = 'awaiting_funds' AND withdrawal_id IS NOT NULL \
         AND (expires_at < now() OR created_at > now() - interval '1 hour') \
         ORDER BY looked_at NULLS FIRST, id LIMIT 20",
    )
    .bind(route.asset())
    .fetch_all(&app.db)
    .await?;
    let gateway = &route.deployment.contracts.gateway;
    for (transfer, id, expired) in waiting {
        sqlx::query("UPDATE transfers SET looked_at = now() WHERE id = $1")
            .bind(transfer)
            .execute(&app.db)
            .await?;
        let id = model::bytes32(&id);
        if let Some(burned) = app.chains.gateway_withdrawal(gateway, &id).await? {
            record_withdrawal(app, route, &id, &burned).await?;
        } else if expired {
            crate::work::deposits::expire(app, transfer).await?;
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Owed {
    id: Vec<u8>,
    recipient: Vec<u8>,
    units: i64,
    transfer_id: Uuid,
}

async fn releases(app: &App, route: &Route) -> anyhow::Result<()> {
    let open: Vec<Owed> = sqlx::query_as(
        "SELECT id, recipient, units, transfer_id FROM route_withdrawals \
         WHERE asset = $1 AND state = 'open' ORDER BY looked_at NULLS FIRST, first_seen LIMIT $2",
    )
    .bind(route.asset())
    .bind(PER_PASS)
    .fetch_all(&app.db)
    .await?;
    let mut failed = None;
    for owed in open {
        sqlx::query("UPDATE route_withdrawals SET looked_at = now() WHERE asset = $1 AND id = $2")
            .bind(route.asset())
            .bind(&owed.id)
            .execute(&app.db)
            .await?;
        if let Err(error) = release(app, route, &owed).await {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Moves one withdrawal towards its coins. Completed only when the vault says that nothing can undo it.
async fn release(app: &App, route: &Route, owed: &Owed) -> anyhow::Result<()> {
    let id = model::bytes32(&owed.id);
    let purpose = format!("release:{}", hex::encode(id));
    if route.courier.released(&id).await? {
        let paid = tx::done_by(app, route, &purpose).await?;
        return released(app, route, owed, paid).await;
    }
    let Some(signatures) = signatures(app, route, &id).await? else {
        let detail = "The tokens are burned, guardians sign the release.";
        return wait_step(app, owed.transfer_id, "authorizing", "signing", detail).await;
    };
    let release = Release {
        id,
        recipient: model::bytes32(&owed.recipient),
        units: u64::try_from(owed.units)?,
    };
    let call = Call::Release {
        release,
        signatures,
    };
    let sent = match tx::carry(app, route, &purpose, &call).await {
        Ok(sent) => sent,
        Err(error) => {
            if tx::refused(&error).is_some() {
                let change = Change {
                    status: "on_hold",
                    reason: Some("vault_refused"),
                    detail: "The vault does not pay it yet, it is tried again.",
                    ..Change::default()
                };
                let mut db = app.db.begin().await?;
                state::apply(&mut db, owed.transfer_id, change).await?;
                db.commit().await?;
            }
            return Err(error);
        }
    };
    let Some(sent) = sent else {
        return Ok(());
    };
    let detail = "The release is sent, waiting until nothing can undo it.";
    wait_step(app, owed.transfer_id, "settling", "confirming", detail).await?;
    sqlx::query("UPDATE transfers SET dest_tx = $2 WHERE id = $1")
        .bind(owed.transfer_id)
        .bind(sent.as_bytes())
        .execute(&app.db)
        .await?;
    Ok(())
}

/// All stored signatures, once a quorum of each group is among them.
async fn signatures(
    app: &App,
    route: &Route,
    id: &[u8; 32],
) -> anyhow::Result<Option<Vec<Signature>>> {
    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT guardian, signature FROM route_signatures WHERE asset = $1 AND id = $2 ORDER BY guardian",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .fetch_all(&app.db)
    .await?;
    let g = &route.guardians;
    let signed = |group: &[[u8; 20]]| {
        rows.iter()
            .filter(|(who, _)| group.iter().any(|m| m.as_slice() == who))
            .count()
    };
    if signed(&g.operators) < g.operator_quorum || signed(&g.cosigners) < g.cosigner_quorum {
        return Ok(None);
    }
    let signatures = rows
        .iter()
        .map(|(_, s)| Signature::try_from(s.as_slice()))
        .collect::<Result<_, _>>()?;
    Ok(Some(signatures))
}

async fn released(app: &App, route: &Route, owed: &Owed, tx: Option<String>) -> anyhow::Result<()> {
    let mut db = app.db.begin().await?;
    let change = Change {
        status: "completed",
        detail: "The vault paid, and nothing can undo it.",
        received: Some(owed.units),
        dest_tx: tx.map(String::into_bytes),
        ..Change::default()
    };
    state::apply(&mut db, owed.transfer_id, change).await?;
    sqlx::query("UPDATE route_withdrawals SET state = 'released' WHERE asset = $1 AND id = $2")
        .bind(route.asset())
        .bind(&owed.id)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    Ok(())
}
