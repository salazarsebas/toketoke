//! One pass of one route: read the network, the gateway and the database, work out what is missing and do it. A
//! pass can be killed anywhere and run again.

use sqlx::PgConnection;
use toketoke_chains::vault::{Call, Deposit, Group, Keys, Release, Signature, signer};
use uuid::Uuid;

use super::{FeePlan, Keys as Stored, Route, Snapshot, tx};
use crate::App;
use crate::chain::{self, Attestation, Burned, GatewayEvent, Issuer};
use crate::model;
use crate::work::state::{self, Change};
use crate::work::submit::{self, Submitted};
use toketoke_chains::vault::Kind;

/// Addresses asked about in one pass: those made within a day, and older ones that were not asked about lately.
const NEW_PER_PASS: i64 = 200;
const OLD_PER_PASS: i64 = 100;
const OLD_EVERY_MINUTES: i32 = 10;
/// Deposits and withdrawals brought up to date in one pass, the longest unvisited first.
const PER_PASS: i64 = 50;
/// Items on their way that are asked about when the vault seems to hold too little.
const RECOUNTED: usize = 100;
/// An attestation that expires sooner may be too late by the time it is in a ledger.
pub(crate) const MARGIN_SECONDS: i64 = 60;
/// A vault that saw its guardians this recently needs no other sign of life.
const LIFE_EVERY_SECONDS: u64 = 86_400;

pub async fn pass(app: &App, route: &Route) -> anyhow::Result<()> {
    route.checked().await?;
    // Read once, so that all of a pass signs and sends for the same set.
    let keys = route.courier.keys().await;
    // One part that cannot be done must not hide the others.
    let mut results = vec![tx::follow(app, route).await, events(app, route).await];
    match &keys {
        Ok(keys) => {
            results.push(snapshot(app, route, keys).await);
            results.push(life(app, route, keys).await);
        }
        Err(error) => results.push(Err(error.clone().into())),
    }
    // A route has one transaction on its way at a time. Sweeps and releases take turns, so that many small deposits
    // do not hold up the withdrawals, nor the other way around.
    let releases_first = tx::last_was_a_sweep(app, route).await?;
    if releases_first && let Ok(keys) = &keys {
        results.push(releases(app, route, keys).await);
    }
    if let Ok(keys) = &keys {
        results.push(addresses(app, route, keys).await);
    }
    results.push(deposits(app, route).await);
    results.push(credits(app, route).await);
    results.push(requests(app, route).await);
    if !releases_first && let Ok(keys) = &keys {
        results.push(releases(app, route, keys).await);
    }
    results.into_iter().collect()
}

/// What is stored about a route goes by the numbers of its vault, and the next vault starts to count again. With another
/// gateway, an old deposit would pass for a new one. So a database stays with the gateways it has seen first.
pub async fn same_gateways(app: &App) -> anyhow::Result<()> {
    for route in app.chains.routes() {
        let asset = route.asset();
        let gateway = &route.deployment.contracts.gateway;
        let stored: String = sqlx::query_scalar(
            "INSERT INTO cursors (name, value) VALUES ($1, $2) \
             ON CONFLICT (name) DO UPDATE SET name = EXCLUDED.name RETURNING value",
        )
        .bind(format!("gateway:{asset}"))
        .bind(gateway)
        .fetch_one(&app.db)
        .await?;
        anyhow::ensure!(
            stored == *gateway,
            "this database has the transfers of {asset} through {stored}, and the deployment file names {gateway}: \
             take a new database"
        );
    }
    Ok(())
}

fn now() -> u64 {
    u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).unwrap_or(0)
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

async fn snapshot(app: &App, route: &Route, keys: &Keys) -> anyhow::Result<()> {
    let c = &route.deployment.contracts;
    let (height, time) = route.courier.tip().await?;
    let (funds, funds_needed) = route.courier.funds().await?;
    if funds < funds_needed {
        let account = route.courier.account();
        tracing::warn!(asset = route.asset(), %account, "our account needs funds");
    }
    let (held, issuer, coming, leaving) = books(app, route).await?;
    let stops = app.chains.gateway_stops(&c.gateway).await?;
    let snapshot = Snapshot {
        height,
        time,
        ledger: issuer.ledger,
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
        operators: app.chains.current_set(&c.operators).await?,
        cosigners: app.chains.current_set(&c.cosigners).await?,
        keys: Some(Stored::new(keys)),
        fees: Some(app.chains.gateway_fees(&c.gateway).await?),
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

pub(crate) async fn cursor(app: &App, name: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT value FROM cursors WHERE name = $1")
        .bind(name)
        .fetch_optional(&app.db)
        .await
}

/// Moved only after everything before it is stored. Reading something again changes nothing.
pub(crate) async fn keep_cursor(app: &App, name: &str, value: &str) -> sqlx::Result<()> {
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
            GatewayEvent::Credited { id, fee, tx } => {
                // What the gateway kept is what it announced, also after a change of the fee.
                sqlx::query(
                    "UPDATE transfers SET dest_tx = COALESCE(dest_tx, $3), fee = $4, \
                     received = CASE WHEN status = 'completed' THEN sent - $4 ELSE received END WHERE id = \
                     (SELECT transfer_id FROM route_deposits WHERE asset = $1 AND id = $2)",
                )
                .bind(route.asset())
                .bind(id.as_slice())
                .bind(tx.as_slice())
                .bind(i64::try_from(fee)?)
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

/// What lets a sweep go on, asked once in a pass and only if coins wait somewhere.
struct Door {
    stopped: bool,
    /// Under the limit that refills.
    available: u64,
    /// Under the one that does not.
    remaining: u64,
}

#[derive(sqlx::FromRow)]
struct Address {
    commit: Vec<u8>,
    seen: i32,
    recipient: String,
    waiting: i64,
    gone: bool,
}

/// Looks at the deposit addresses and has the vault take what waits at them, once both groups of guardians signed
/// for it. Until then the coins stay where the depositor can take them back.
async fn addresses(app: &App, route: &Route, keys: &Keys) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM route_sweeps WHERE asset = $1 AND expiry <= $2")
        .bind(route.asset())
        .bind(i64::try_from(now())?)
        .execute(&app.db)
        .await?;
    // One address that is paid again and again goes behind those that had no turn yet. An address without a refund
    // is one of an earlier deployment.
    let due: Vec<Address> = sqlx::query_as(
        "(SELECT commit, seen, recipient, waiting, gone_at IS NOT NULL AS gone FROM route_addresses WHERE asset = $1 AND refund IS NOT NULL \
          AND created_at > now() - interval '1 day' ORDER BY looked_at NULLS FIRST, seen, created_at LIMIT $2) \
         UNION ALL (SELECT commit, seen, recipient, waiting, gone_at IS NOT NULL AS gone FROM route_addresses WHERE asset = $1 \
          AND refund IS NOT NULL AND created_at <= now() - interval '1 day' \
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
    let commits: Vec<[u8; 32]> = due.iter().map(|a| model::bytes32(&a.commit)).collect();
    look(app, route, &commits, "now()").await?;
    let waiting = route.courier.waiting(&commits).await?;
    let mut door = None;
    let mut failed = None;
    for ((commit, address), units) in commits.iter().zip(&due).zip(waiting) {
        let done = visit(app, route, keys, commit, address, units, &mut door).await;
        if let Err(error) = done {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// One deposit address, with what waits at it now.
async fn visit(
    app: &App,
    route: &Route,
    keys: &Keys,
    commit: &[u8; 32],
    address: &Address,
    units: u64,
    door: &mut Option<Door>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE route_addresses SET waiting = $3, \
         gone_at = CASE WHEN $3 > 0 THEN NULL WHEN waiting > 0 THEN COALESCE(gone_at, now()) ELSE gone_at END \
         WHERE asset = $1 AND commit = $2",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(i64::try_from(units)?)
    .execute(&app.db)
    .await?;
    let seen = u32::try_from(address.seen)?;
    if units == 0 {
        // Still on the way to being noticed: ask again at once.
        if address.waiting > 0 {
            look(app, route, &[*commit], "NULL").await?;
        }
        if address.waiting == 0 && !address.gone {
            return Ok(());
        }
        return refunded(app, route, commit, seen).await;
    }
    if units < route.deployment.rules.minimum {
        let detail =
            "Less than the smallest deposit is at the address. Send more, or take it back.";
        return announce(
            app,
            route,
            commit,
            "on_hold",
            None,
            Some("below_minimum"),
            detail,
        )
        .await;
    }
    look(app, route, &[*commit], "NULL").await?;
    // Once the vault has the coins they cannot be taken back, so it is asked first whether they can be credited.
    if door.is_none() {
        let c = &route.deployment.contracts;
        let issuer = app.chains.issuer(&c.issuer).await?;
        *door = Some(Door {
            stopped: app.chains.gateway_stops(&c.gateway).await?.credits,
            available: issuer.available,
            remaining: issuer.remaining,
        });
    }
    let holder = app
        .chains
        .holder(&address.recipient, &route.deployment.token_asset)
        .await?;
    let held = match door {
        _ if !holder.exists => Some((
            "action_required",
            "account_missing",
            "The account does not exist yet.",
        )),
        _ if !holder.trusts_token => Some((
            "action_required",
            "trustline_missing",
            "The account does not accept the token yet.",
        )),
        Some(door) if door.stopped => Some(("on_hold", "stopped", "Deposits are stopped.")),
        // The vault takes a large amount in parts, and the first limit refills between them.
        Some(door)
            if door.available < units.min(route.deployment.rules.maximum)
                || door.remaining < units =>
        {
            Some((
                "on_hold",
                "limit_reached",
                "Waiting for room under the limit of new tokens.",
            ))
        }
        _ => None,
    };
    sqlx::query("UPDATE route_addresses SET held = $3 WHERE asset = $1 AND commit = $2")
        .bind(route.asset())
        .bind(commit.as_slice())
        .bind(held.map(|(_, reason, _)| reason))
        .execute(&app.db)
        .await?;
    if let Some((status, reason, detail)) = held {
        return announce(app, route, commit, status, None, Some(reason), detail).await;
    }
    let detail = "Coins are at the address, the vault takes them once the guardians sign for it.";
    let step = Some("confirming");
    announce(app, route, commit, "confirming", step, None, detail).await?;
    sweep(app, route, keys, commit, seen).await
}

/// The transfers that wait at an address and have no deposit yet.
const UNSWEPT: &str = "SELECT id FROM transfers t WHERE asset = $1 AND route_commit = $2 AND direction = 'deposit' \
     AND status <> 'refunded' AND NOT EXISTS (SELECT 1 FROM route_deposits d WHERE d.transfer_id = t.id)";

async fn announce(
    app: &App,
    route: &Route,
    commit: &[u8; 32],
    status: &str,
    step: Option<&str>,
    reason: Option<&str>,
    detail: &str,
) -> anyhow::Result<()> {
    let transfers: Vec<Uuid> = sqlx::query_scalar(UNSWEPT)
        .bind(route.asset())
        .bind(commit.as_slice())
        .fetch_all(&app.db)
        .await?;
    for transfer in transfers {
        let mut db = app.db.begin().await?;
        let change = Change {
            status,
            step,
            reason,
            detail,
            ..Change::default()
        };
        state::apply(&mut db, transfer, change).await?;
        db.commit().await?;
    }
    Ok(())
}

/// How long a sweep by somebody else may take until nothing can undo it, and then some. In seconds.
fn patience(route: &Route) -> i32 {
    match route.deployment.kind {
        Kind::Ethereum => 3_600,
        Kind::Solana | Kind::Starknet => 900,
    }
}

/// Coins that left an address and that no deposit accounts for were taken back by their depositor.
async fn refunded(app: &App, route: &Route, commit: &[u8; 32], seen: u32) -> anyhow::Result<()> {
    let due: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM route_addresses WHERE asset = $1 AND commit = $2 \
         AND gone_at < now() - $3 * interval '1 second') AND NOT EXISTS (SELECT 1 FROM route_txs \
         WHERE asset = $1 AND purpose = $4 AND state IN ('open','applied'))",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(patience(route))
    .bind(tx::sweep_of(commit, seen))
    .fetch_one(&app.db)
    .await?;
    if !due {
        // One that waits to be decided is asked about again in every pass.
        sqlx::query(
            "UPDATE route_addresses SET looked_at = NULL WHERE asset = $1 AND commit = $2 AND gone_at IS NOT NULL",
        )
        .bind(route.asset())
        .bind(commit.as_slice())
        .execute(&app.db)
        .await?;
        return Ok(());
    }
    let detail = "The coins were taken back from the deposit address before the vault took them.";
    announce(app, route, commit, "refunded", None, None, detail).await?;
    sqlx::query("UPDATE route_addresses SET gone_at = NULL WHERE asset = $1 AND commit = $2")
        .bind(route.asset())
        .bind(commit.as_slice())
        .execute(&app.db)
        .await?;
    Ok(())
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

/// Signatures by expiry and guardian, as `quorum_of` reads them.
type Signed = (i64, Vec<u8>, Vec<u8>);

/// The signatures that end at the same time and are a quorum of both groups, the latest such time first. Rows are
/// ordered by expiry, the latest first.
fn quorum_of(
    rows: &[Signed],
    operators: &Group,
    cosigners: &Group,
) -> Option<(u64, Vec<Signature>)> {
    let enough = |same: &[Signed], group: &Group| {
        let signed = same
            .iter()
            .filter(|(_, who, _)| group.names.iter().any(|n| n.as_slice() == who));
        signed.count() >= usize::from(group.quorum)
    };
    let same = rows
        .chunk_by(|a, b| a.0 == b.0)
        .find(|same| enough(same, operators) && enough(same, cosigners))?;
    let signatures = same
        .iter()
        .map(|(_, _, s)| Signature::try_from(s.as_slice()))
        .collect::<Result<_, _>>()
        .ok()?;
    Some((u64::try_from(same.first()?.0).ok()?, signatures))
}

async fn sweep(
    app: &App,
    route: &Route,
    keys: &Keys,
    commit: &[u8; 32],
    known: u32,
) -> anyhow::Result<()> {
    let rows: Vec<Signed> = sqlx::query_as(
        "SELECT expiry, guardian, signature FROM route_sweeps WHERE asset = $1 AND commit = $2 \
         AND guardian_set = $3 AND expiry > $4 ORDER BY expiry DESC, guardian",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(i64::from(keys.guardians.set))
    .bind(i64::try_from(now())? + MARGIN_SECONDS)
    .fetch_all(&app.db)
    .await?;
    let groups = &keys.guardians.groups;
    let Some((expiry, signatures)) = quorum_of(&rows, &groups.operators, &groups.cosigners) else {
        return Ok(());
    };
    let call = Call::Sweep {
        commit: *commit,
        known,
        expiry,
        signatures,
    };
    let purpose = tx::sweep_of(commit, known);
    tx::carry(app, route, &purpose, &call).await?;
    Ok(())
}

/// Names the current guardians again, so that the vault knows that they are there although nothing was swept.
async fn life(app: &App, route: &Route, keys: &Keys) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM route_lives WHERE asset = $1 AND expiry <= $2")
        .bind(route.asset())
        .bind(i64::try_from(now())?)
        .execute(&app.db)
        .await?;
    let recovery = keys.pending.as_ref().is_some_and(|p| p.recovery);
    let age = now().saturating_sub(keys.active);
    let groups = &keys.guardians.groups;
    // A proposal takes the place of a pending one, so a change of keys that waits for its signatures is left alone
    // unless it has waited so long that the recovery holders come close.
    let changing = keys
        .pending
        .as_ref()
        .is_some_and(|p| !p.recovery && p.groups != *groups);
    // As the guardians do: with a short `quiet` a day would be too late.
    let often = LIFE_EVERY_SECONDS.min(keys.quiet / 2);
    if !recovery && (age < often || changing && age < keys.quiet / 2) {
        return Ok(());
    }
    let rows: Vec<Signed> = sqlx::query_as(
        "SELECT expiry, guardian, signature FROM route_lives WHERE asset = $1 AND guardian_set = $2 \
         AND expiry > $3 ORDER BY expiry DESC, guardian",
    )
    .bind(route.asset())
    .bind(i64::from(keys.guardians.set))
    .bind(i64::try_from(now())? + MARGIN_SECONDS)
    .fetch_all(&app.db)
    .await?;
    let Some((expiry, signatures)) = quorum_of(&rows, &groups.operators, &groups.cosigners) else {
        return Ok(());
    };
    // One for each time the vault saw them, and one more for each recovery that has to go.
    let since = keys
        .pending
        .as_ref()
        .filter(|p| p.recovery)
        .map_or(keys.active, |p| p.since);
    let purpose = format!("life:{}:{since}", keys.guardians.set);
    let call = Call::Propose {
        groups: groups.clone(),
        expiry,
        signatures,
    };
    tx::carry(app, route, &purpose, &call).await?;
    Ok(())
}

/// Stores what the vault took, once nothing can undo it. Where a deposit can only be found by its address, the new
/// addresses are asked about, and older ones after they had their turn in `addresses`.
async fn deposits(app: &App, route: &Route) -> anyhow::Result<()> {
    let known: Vec<(Vec<u8>, i32)> = sqlx::query_as(
        "SELECT commit, seen FROM route_addresses WHERE asset = $1 AND refund IS NOT NULL AND \
         (created_at > now() - interval '1 day' OR looked_at IS NULL OR looked_at > now() - interval '1 minute')",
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

/// The smallest fees of the gateway.
async fn fees(app: &App, route: &Route) -> anyhow::Result<FeePlan> {
    let gateway = &route.deployment.contracts.gateway;
    Ok(app.chains.gateway_fees(gateway).await?)
}

/// A deposit goes to the transfer that waits at its address. A second or third one makes its own.
async fn store(app: &App, route: &Route, d: &Deposit) -> anyhow::Result<()> {
    let units = i64::try_from(d.units)?;
    let plan = fees(app, route).await?;
    let least = plan.at(now(), true);
    let fee = i64::try_from(route.deployment.rules.fee(d.units, least).min(d.units))?;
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
    let waiting: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "{UNSWEPT} ORDER BY id LIMIT 1"
    )))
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
    // What is at the address now is asked again.
    sqlx::query(
        "UPDATE route_addresses SET seen = seen + 1, waiting = 0, gone_at = NULL, looked_at = NULL \
         WHERE asset = $1 AND commit = $2",
    )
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
    memo: Option<String>,
}

async fn credits(app: &App, route: &Route) -> anyhow::Result<()> {
    let open: Vec<Open> = sqlx::query_as(
        "SELECT d.id, d.units, d.transfer_id, a.recipient, a.memo FROM route_deposits d \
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
    // With the gateway, because the vault of a later deployment counts its deposits from the start again.
    let purpose = format!("route-credit:{}:{}", c.gateway, hex::encode(id));
    // Ours, if it is applied, needs no answer from a server that may not have seen it yet.
    let tx = submit::applied(app, &purpose).await?;
    if tx.is_some() || app.chains.gateway_credited(&c.gateway, &id).await? {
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
        memo: d.memo.as_deref().map(str::parse).transpose()?,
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
    let rows = sqlx::query_as(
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
    complete(app, registry, rows).await
}

/// The first of `rows` that are enough for `registry` and name the same set and expiry. They are set, expiry, key and
/// signature, sorted.
pub(crate) async fn complete(
    app: &App,
    registry: &str,
    rows: Vec<(i64, i64, Vec<u8>, Vec<u8>)>,
) -> anyhow::Result<Option<Attestation>> {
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

async fn releases(app: &App, route: &Route, keys: &Keys) -> anyhow::Result<()> {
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
        if let Err(error) = release(app, route, keys, &owed).await {
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Moves one withdrawal towards its coins. Completed only when the vault says that nothing can undo it.
async fn release(app: &App, route: &Route, keys: &Keys, owed: &Owed) -> anyhow::Result<()> {
    let id = model::bytes32(&owed.id);
    let purpose = format!("release:{}", hex::encode(id));
    if route.courier.released(&id).await? {
        let paid = tx::done_by(app, route, &purpose).await?;
        return released(app, route, owed, paid).await;
    }
    let release = Release {
        id,
        recipient: model::bytes32(&owed.recipient),
        units: u64::try_from(owed.units)?,
    };
    let Some(signatures) = signatures(app, route, keys, &release).await? else {
        let detail = "The tokens are burned, guardians sign the release.";
        return wait_step(app, owed.transfer_id, "authorizing", "signing", detail).await;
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

/// The signatures for the vault's current set, once a quorum of each group is among them. Those of an earlier set are
/// worth nothing, and the release is offered to guardians again.
async fn signatures(
    app: &App,
    route: &Route,
    keys: &Keys,
    release: &Release,
) -> anyhow::Result<Option<Vec<Signature>>> {
    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT guardian, signature FROM route_signatures WHERE asset = $1 AND id = $2 AND guardian_set = $3 \
         ORDER BY guardian",
    )
    .bind(route.asset())
    .bind(release.id.as_slice())
    .bind(i64::from(keys.guardians.set))
    .fetch_all(&app.db)
    .await?;
    let digest = route
        .courier
        .route()
        .release(release, keys.guardians.set)
        .digest();
    let groups = &keys.guardians.groups;
    // A set number that a chain went back from could come again with other keys.
    let rows: Vec<Signed> = rows
        .into_iter()
        .filter(|(who, s)| {
            Signature::try_from(s.as_slice())
                .ok()
                .and_then(|s| signer(&digest, &s))
                .is_some_and(|signed| signed.as_slice() == who)
        })
        .map(|(who, s)| (0, who, s))
        .collect();
    Ok(quorum_of(&rows, &groups.operators, &groups.cosigners).map(|(_, s)| s))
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
