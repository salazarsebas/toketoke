//! Out of Stellar: learn of requests, approve them, collect Bitcoin signatures, send, settle.

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::deposits;
use super::state::{self, Change};
use super::submit::{self, Submitted};
use crate::App;
use crate::chain::{
    Bridge, Built, Call, ChainError, Coin, Event, OrderState, Stage, Txid, Withdrawal,
};
use crate::model;
use crate::work::{scan, signed};

/// The most one approval pays.
const PAYEES_PER_RECORD: usize = 50;
/// Blocks a payout may wait in the mempool before its child offers more.
const PATIENCE_BLOCKS: u64 = 3;
/// Orders brought up to date in one pass, the longest unvisited first.
const ORDERS_PER_PASS: i64 = 100;
/// A child may have 1,000 virtual bytes.
const COINS_PER_CHILD: usize = 12;

pub async fn events(app: &App) -> anyhow::Result<()> {
    let cursor: Option<String> =
        sqlx::query_scalar("SELECT value FROM cursors WHERE name = 'events'")
            .fetch_optional(&app.db)
            .await?;
    let (events, next) = app.chains.events(cursor.as_deref()).await?;
    for event in events {
        apply_event(app, event).await?;
    }
    // Moved only after everything before it is applied. Reading an event again changes nothing.
    sqlx::query(
        "INSERT INTO cursors (name, value) VALUES ('events', $1) ON CONFLICT (name) DO UPDATE SET value = $1",
    )
    .bind(next)
    .execute(&app.db)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments, reason = "the columns of one row")]
async fn stop_event(
    app: &App,
    tx: &[u8; 32],
    deposits: bool,
    stopped: bool,
    by: Option<String>,
    until: Option<u64>,
    ledger: u32,
    at: Option<u64>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO stop_events (tx, direction, stopped, by_account, until, ledger, at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
    )
    .bind(tx.as_slice())
    .bind(if deposits { "deposit" } else { "withdrawal" })
    .bind(stopped)
    .bind(by)
    .bind(until.map(i64::try_from).transpose()?)
    .bind(i64::from(ledger))
    .bind(at.map(i64::try_from).transpose()?)
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn apply_event(app: &App, event: Event) -> anyhow::Result<()> {
    match event {
        Event::Stopped {
            deposits,
            by,
            until,
            ledger,
            at,
            tx,
        } => {
            stop_event(app, &tx, deposits, true, Some(by), until, ledger, at).await?;
        }
        Event::Resumed {
            deposits,
            ledger,
            tx,
        } => {
            stop_event(app, &tx, deposits, false, None, None, ledger, None).await?;
        }
        Event::Requested { id, tx } => {
            if let Some(w) = app.chains.withdrawal(&id).await? {
                let transfer = transfer_of(app, &id, &w).await?;
                source(app, transfer, &tx).await?;
                reflect(app, transfer, &w).await?;
            }
        }
        Event::Approved { ids, order, .. } => {
            record_order(app, &order).await?;
            for id in ids {
                let deposit: Option<(Vec<u8>, i32)> = sqlx::query_as(
                    "SELECT source_tx, source_index FROM transfers WHERE direction = 'deposit' AND message_id = $1",
                )
                .bind(id.as_slice())
                .fetch_optional(&app.db)
                .await?;
                if let Some((txid, vout)) = deposit {
                    deposits::refused(app, &txid, vout, Some(&order)).await?;
                } else if let Some(w) = app.chains.withdrawal(&id).await? {
                    let transfer = transfer_of(app, &id, &w).await?;
                    reflect(app, transfer, &w).await?;
                }
            }
        }
        Event::Cancelled { id, tx } => {
            if let Some(w) = app.chains.withdrawal(&id).await? {
                let transfer = transfer_of(app, &id, &w).await?;
                sqlx::query(
                    "UPDATE transfers SET refund_tx = COALESCE(refund_tx, $2) WHERE id = $1",
                )
                .bind(transfer)
                .bind(tx.as_slice())
                .execute(&app.db)
                .await?;
                reflect(app, transfer, &w).await?;
            }
        }
        Event::Credited { txid, vout, tx } => {
            deposits::credited(app, &txid, i32::try_from(vout)?, Some(tx.to_vec())).await?;
        }
        Event::Settled { order, .. } => {
            record_order(app, &order).await?;
        }
    }
    Ok(())
}

async fn record_order(app: &App, order: &Txid) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO orders (txid) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(order.as_slice())
        .execute(&app.db)
        .await?;
    Ok(())
}

/// The transfer of a withdrawal, created here when the wallet called the bridge without asking us first.
async fn transfer_of(app: &App, id: &[u8; 32], w: &Withdrawal) -> anyhow::Result<Uuid> {
    let new = Uuid::now_v7();
    let mut tx = app.db.begin().await?;
    let sats = i64::try_from(w.sats.saturating_add(w.fee_sats))?;
    let inserted = sqlx::query(
        "INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, external_address, withdrawal_id, source_chain_name) \
         VALUES ($1, 0, $2, ''::bytea, 'withdrawal', 'awaiting_funds', $3, $4, $5, $6, $7, 'stellar') \
         ON CONFLICT DO NOTHING",
    )
    .bind(new)
    .bind(format!("stellar:{}", hex::encode(id)))
    .bind(sats)
    .bind(i64::try_from(w.fee_sats)?)
    .bind(&w.owner)
    .bind(&w.recipient)
    .bind(id.as_slice())
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 1 {
        state::record(
            &mut tx,
            new,
            1,
            "awaiting_funds",
            None,
            None,
            "A withdrawal requested on Stellar.",
            None,
        )
        .await?;
    }
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM transfers WHERE withdrawal_id = $1 AND asset = 'btc'")
            .bind(id.as_slice())
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    Ok(id)
}

async fn source(app: &App, transfer: Uuid, tx: &[u8; 32]) -> sqlx::Result<()> {
    sqlx::query("UPDATE transfers SET source_tx = COALESCE(source_tx, $2) WHERE id = $1")
        .bind(transfer)
        .bind(tx.as_slice())
        .execute(&app.db)
        .await?;
    Ok(())
}

/// Brings a transfer to what the bridge says about its withdrawal. The bridge is the truth, events only hurry.
async fn reflect(app: &App, transfer: Uuid, w: &Withdrawal) -> anyhow::Result<()> {
    let bridge = app.chains.bridge().await?;
    let sats = i64::try_from(w.sats.saturating_add(w.fee_sats))?;
    let fee = i64::try_from(w.fee_sats)?;
    let base = Change {
        sent: Some(sats),
        fee: Some(fee),
        external_address: Some(&w.recipient),
        ..Change::default()
    };
    let change = match (w.stage, w.order) {
        (Stage::Cancelled, _) => Change {
            status: "refunded",
            reason: Some("cancelled_by_sender"),
            detail: "The sender took the tokens back.",
            received: Some(sats),
            ..base
        },
        (Stage::Requested, _) => {
            let (status, reason, detail) = if bridge.payouts_stop.is_some() {
                ("on_hold", Some("stopped"), "Payouts are stopped.")
            } else if waits(&bridge, w) {
                (
                    "on_hold",
                    Some("limit_reached"),
                    "A large payout waits before it can be approved.",
                )
            } else if w.sats > bridge.payout_available_sats {
                (
                    "on_hold",
                    Some("limit_reached"),
                    "Waiting for room under the payout limit.",
                )
            } else {
                (
                    "authorizing",
                    None,
                    "Tokens are in escrow, the payout is being approved.",
                )
            };
            let step = (status == "authorizing").then_some("requested");
            Change {
                status,
                step,
                reason,
                detail,
                ..base
            }
        }
        (Stage::Approved, Some(order)) => {
            record_order(app, &order).await?;
            let (state, unfunded): (String, bool) =
                sqlx::query_as("SELECT state, unfunded FROM orders WHERE txid = $1")
                    .bind(order.as_slice())
                    .fetch_one(&app.db)
                    .await?;
            // Later states belong to the payout job.
            if state != "signing" || unfunded {
                return Ok(());
            }
            Change {
                status: "authorizing",
                step: Some("signing"),
                reason: None,
                detail: "Approved, collecting the Bitcoin signatures.",
                dest_tx: Some(order.to_vec()),
                ..base
            }
        }
        (Stage::Approved, None) => return Ok(()),
    };
    let dest = change.dest_tx.clone();
    let mut tx = app.db.begin().await?;
    state::apply(&mut tx, transfer, change).await?;
    // The status can stay the same while the order appears.
    sqlx::query("UPDATE transfers SET dest_tx = COALESCE($2, dest_tx) WHERE id = $1")
        .bind(transfer)
        .bind(dest)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

fn waits(bridge: &Bridge, w: &Withdrawal) -> bool {
    let now = u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).unwrap_or(0);
    w.sats >= bridge.large_payout_sats
        && now
            < w.requested_at
                .saturating_add(bridge.large_payout_wait_seconds)
}

/// Looks at every open withdrawal and approves what may be approved, one transaction at a time.
pub async fn approve(app: &App) -> anyhow::Result<()> {
    // Each group takes turns, so that rows that cannot move yet never keep the others out. Requests nobody announced
    // are found by the events, the newest ones are asked about as well.
    let open: Vec<(Uuid, Vec<u8>, bool)> = sqlx::query_as(
        "(SELECT id, withdrawal_id, COALESCE(expires_at < now(), false) FROM transfers \
          WHERE asset = 'btc' AND direction = 'withdrawal' AND status IN ('on_hold','authorizing') AND withdrawal_id IS NOT NULL \
          ORDER BY looked_at NULLS FIRST, id LIMIT 200) UNION ALL \
         (SELECT id, withdrawal_id, COALESCE(expires_at < now(), false) FROM transfers \
          WHERE asset = 'btc' AND direction = 'withdrawal' AND status = 'awaiting_funds' AND withdrawal_id IS NOT NULL \
          AND (expires_at < now() OR created_at > now() - interval '1 hour') \
          ORDER BY looked_at NULLS FIRST, id LIMIT 20)",
    )
    .fetch_all(&app.db)
    .await?;
    let mut ready = Vec::new();
    let mut room = None;
    for (transfer, id, expired) in open {
        sqlx::query("UPDATE transfers SET looked_at = now() WHERE id = $1")
            .bind(transfer)
            .execute(&app.db)
            .await?;
        let id = model::bytes32(&id);
        let Some(w) = app.chains.withdrawal(&id).await? else {
            if expired {
                deposits::expire(app, transfer).await?;
            }
            continue;
        };
        reflect(app, transfer, &w).await?;
        if w.stage != Stage::Requested || ready.len() == PAYEES_PER_RECORD {
            continue;
        }
        let bridge = app.chains.bridge().await?;
        let left = room.get_or_insert(bridge.payout_available_sats);
        if bridge.payouts_stop.is_some() || waits(&bridge, &w) || w.sats > *left {
            continue;
        }
        *left -= w.sats;
        ready.push((id, transfer));
    }
    // One record pays them all, so that they do not wait for one another's change. The bridge wants the ids in order.
    ready.sort_unstable();
    if ready.len() > 1 && record(app, &ready).await? {
        return Ok(());
    }
    // One bad request must not hold up the others.
    for one in ready {
        if record(app, &[one]).await? {
            break;
        }
    }
    Ok(())
}

/// Approves these in one record. False if the bridge refuses, or there was nothing to do.
async fn record(app: &App, ready: &[([u8; 32], Uuid)]) -> anyhow::Result<bool> {
    let ids: Vec<[u8; 32]> = ready.iter().map(|(id, _)| *id).collect();
    let purpose = format!("approve:{}", hex::encode(Sha256::digest(ids.concat())));
    let call = Call::Approve {
        withdrawals: ids,
        coins: deposits::spendable(app).await?,
    };
    match submit::call(app, &purpose, &call).await {
        Ok(Submitted::Nothing) => Ok(false),
        Ok(done) => {
            if matches!(done, Submitted::Applied(_)) {
                for (id, transfer) in ready {
                    if let Some(w) = app.chains.withdrawal(id).await? {
                        reflect(app, *transfer, &w).await?;
                    }
                }
            }
            Ok(true)
        }
        Err(error) if matches!(error.downcast_ref(), Some(ChainError::Refused(_))) => {
            tracing::warn!(%purpose, payees = ready.len(), %error, "approval refused");
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Broadcasts signed payouts, waits for them to be final and tells the bridge.
pub async fn payouts(app: &App) -> anyhow::Result<()> {
    let bridge = app.chains.bridge().await?;
    let tip = app.chains.bitcoin_tip().await?.height;
    let orders: Vec<(Vec<u8>, String)> = sqlx::query_as(
        "SELECT txid, state FROM orders WHERE state IN ('signing','broadcast','mined') \
         ORDER BY looked_at NULLS FIRST, created_at LIMIT $1",
    )
    .bind(ORDERS_PER_PASS)
    .fetch_all(&app.db)
    .await?;
    let mut sending = false;
    let mut failed = None;
    for (txid, state) in orders {
        sqlx::query("UPDATE orders SET looked_at = now() WHERE txid = $1")
            .bind(&txid)
            .execute(&app.db)
            .await?;
        let order = model::bytes32(&txid);
        if let Err(error) = payout(app, &bridge, tip, &order, &state, &mut sending).await {
            tracing::warn!(order = %model::bitcoin_hex(&order), %error, "payout step failed");
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), Err)
}

async fn payout(
    app: &App,
    bridge: &Bridge,
    tip: u64,
    order: &Txid,
    state: &str,
    sending: &mut bool,
) -> anyhow::Result<()> {
    let recorded = app.chains.order_state(order).await?;
    if recorded == Some(OrderState::Lost) {
        return lost(app, order).await;
    }
    let seen = app.chains.bitcoin_confirmations(order).await?;
    let height = seen
        .filter(|n| *n > 0)
        .map(|n| i64::try_from(tip.saturating_sub(n - 1)))
        .transpose()?;
    let done = recorded == Some(OrderState::Done);
    let is_final = done || seen.is_some_and(|n| n >= u64::from(bridge.confirmations));
    if is_final {
        // Before the order is closed. Who signed is worth less than closing it, so a failure only warns.
        if let Err(error) = signed::payout(app, order).await {
            tracing::warn!(%error, "signers not recorded");
        }
        paid(app, order, height, done).await?;
        let proven = height
            .and_then(|h| u64::try_from(h).ok())
            .is_some_and(|h| h + u64::from(bridge.confirmations) <= bridge.light_height + 1);
        if !done && proven && !*sending {
            let purpose = format!("settle:{}", hex::encode(order));
            match submit::call(app, &purpose, &Call::Settle { order: *order }).await {
                Ok(Submitted::Applied(_)) => paid(app, order, height, true).await?,
                Ok(Submitted::Pending) => *sending = true,
                Ok(Submitted::Nothing) => {}
                Err(error) => return Err(error),
            }
        }
        return Ok(());
    }
    if seen.is_some_and(|n| n > 0) {
        return sent(app, order, height).await;
    }
    if state == "mined" {
        // The block left the best chain. The same transaction goes out again.
        sqlx::query("UPDATE orders SET state = 'signing' WHERE txid = $1")
            .bind(order.as_slice())
            .execute(&app.db)
            .await?;
    }
    broadcast(app, tip, order, seen.is_some()).await
}

/// Something else spent the payout's coin. The bridge owes its withdrawals and refunds again, and they wait for a new
/// one.
async fn lost(app: &App, order: &Txid) -> anyhow::Result<()> {
    let owed: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT id, withdrawal_id FROM transfers \
         WHERE direction = 'withdrawal' AND dest_tx = $1 AND withdrawal_id IS NOT NULL",
    )
    .bind(order.as_slice())
    .fetch_all(&app.db)
    .await?;
    for (transfer, id) in owed {
        if let Some(w) = app.chains.withdrawal(&model::bytes32(&id)).await? {
            reflect(app, transfer, &w).await?;
        }
        sqlx::query(
            "UPDATE transfers SET dest_tx = NULL, dest_height = NULL WHERE id = $1 AND dest_tx = $2",
        )
        .bind(transfer)
        .bind(order.as_slice())
        .execute(&app.db)
        .await?;
    }
    sqlx::query(
        "UPDATE transfers SET refund_tx = NULL, refund_height = NULL WHERE direction = 'deposit' AND refund_tx = $1",
    )
    .bind(order.as_slice())
    .execute(&app.db)
    .await?;
    put_away(app, order, "lost").await
}

/// Not looked at again.
async fn put_away(app: &App, order: &Txid, state: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE orders SET state = $2 WHERE txid = $1")
        .bind(order.as_slice())
        .bind(state)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// The package a payout went out with.
#[derive(sqlx::FromRow)]
struct Sent {
    parent: Option<Vec<u8>>,
    child: Option<Vec<u8>>,
    fee_rate: Option<i64>,
    child_height: Option<i64>,
}

/// Sends a signed payout that is not in a block: the first time, again if the mempool forgot it, and with a child
/// that pays more if it has waited too long.
async fn broadcast(app: &App, tip: u64, order: &Txid, in_mempool: bool) -> anyhow::Result<()> {
    if !in_mempool && !app.chains.worth_paying(order).await? {
        return put_away(app, order, "skipped").await;
    }
    let wallet = app.chains.wallet();
    let last: Sent =
        sqlx::query_as("SELECT parent, child, fee_rate, child_height FROM orders WHERE txid = $1")
            .bind(order.as_slice())
            .fetch_one(&app.db)
            .await?;
    let mut rate = wallet.rate;
    let stored = last.parent.zip(last.child);
    if let Some((parent, child)) = &stored {
        let paid = last.fee_rate.map_or(Ok(wallet.rate), u64::try_from)?;
        let since = last.child_height.map_or(Ok(tip), u64::try_from)?;
        if tip.saturating_sub(since) > PATIENCE_BLOCKS && paid < wallet.rate_max {
            rate = paid.saturating_mul(2).min(wallet.rate_max);
        } else if in_mempool {
            return sent(app, order, None).await;
        } else {
            match app.chains.send_package(parent, child).await {
                Ok(()) => return sent(app, order, None).await,
                // A child that can no longer be sent is built again.
                Err(ChainError::Refused(why)) => {
                    tracing::warn!(order = %model::bitcoin_hex(order), %why, "the stored payout was refused");
                    rate = paid;
                }
                Err(error) => return Err(error.into()),
            }
        }
    } else if in_mempool {
        return sent(app, order, None).await;
    }
    let signed: Vec<(Vec<u8>, Vec<Vec<u8>>)> = sqlx::query_as(
        "SELECT key, signatures FROM payout_signatures WHERE order_txid = $1 ORDER BY key",
    )
    .bind(order.as_slice())
    .fetch_all(&app.db)
    .await?;
    if signed.is_empty() {
        return Ok(());
    }
    let inputs = app.chains.order_inputs(order).await?;
    // A replacement spends the coins of the child it replaces, and others only if those are not enough.
    let (own, others) = fee_coins(app, order, tip).await?;
    let mut built = None;
    if !own.is_empty() {
        built = Some(app.chains.build_payout(order, &signed, &own, rate).await?);
    }
    if !matches!(built, Some(Built::Package { .. })) {
        let all: Vec<Coin> = own
            .into_iter()
            .chain(others)
            .take(COINS_PER_CHILD)
            .collect();
        built = Some(app.chains.build_payout(order, &signed, &all, rate).await?);
    }
    match built {
        Some(Built::Package {
            parent,
            child,
            spends,
        }) => {
            store(app, order, &parent, &child, rate, tip, &spends).await?;
            app.chains.send_package(&parent, &child).await?;
            tracing::info!(order = %model::bitcoin_hex(order), rate, "payout broadcast");
            // A coin that a payout spends is not offered for sweeping.
            for (txid, vout) in inputs {
                sqlx::query("UPDATE deposits SET relocated = true WHERE txid = $1 AND vout = $2")
                    .bind(txid.as_slice())
                    .bind(i32::try_from(vout)?)
                    .execute(&app.db)
                    .await?;
            }
            sent(app, order, None).await
        }
        // The dearer child cannot be paid. The one that is out stays.
        _ if stored.is_some() => {
            if let Some((parent, child)) = stored.filter(|_| !in_mempool) {
                app.chains.send_package(&parent, &child).await?;
            }
            Ok(())
        }
        Some(Built::Unfunded { missing_sats }) => {
            // Coins in another payout's child come back as change with its block.
            if deposits::fee_balance(app).await? >= wallet.needed_sats {
                tracing::info!(order = %model::bitcoin_hex(order), "waiting for a confirmed fee coin");
                return Ok(());
            }
            let address = wallet.address;
            tracing::warn!(%address, missing_sats, order = %model::bitcoin_hex(order), "the fee wallet cannot pay");
            unfunded(app, order).await
        }
        _ => Ok(()),
    }
}

/// Mined coins of the fee wallet: those of this order's child, and those no waiting child holds. Only mined ones,
/// because a child may have just one parent that waits, and that is the payout.
async fn fee_coins(app: &App, order: &Txid, tip: u64) -> anyhow::Result<(Vec<Coin>, Vec<Coin>)> {
    let (_, script) = scan::our_scripts(app).await?;
    let tip = i64::try_from(tip)?;
    let query = |own: bool| {
        let condition = if own {
            "EXISTS (SELECT 1 FROM child_inputs i WHERE i.txid = c.txid AND i.vout = c.vout AND i.order_txid = $2)"
        } else {
            "NOT EXISTS (SELECT 1 FROM child_inputs i JOIN orders o ON o.txid = i.order_txid \
             WHERE i.txid = c.txid AND i.vout = c.vout AND (o.txid = $2 OR o.state IN ('signing','broadcast')))"
        };
        format!(
            "SELECT c.txid, c.vout, c.sats FROM coins c WHERE c.script = $1 AND c.spent_height IS NULL \
             AND (NOT c.coinbase OR c.height <= $4) AND {condition} ORDER BY c.sats DESC LIMIT $3"
        )
    };
    let mut found = Vec::new();
    for own in [true, false] {
        let rows: Vec<(Vec<u8>, i32, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(query(own)))
            .bind(&script)
            .bind(order.as_slice())
            .bind(i64::try_from(COINS_PER_CHILD)?)
            .bind(tip + 1 - scan::MATURITY)
            .fetch_all(&app.db)
            .await?;
        found.push(deposits::coins(rows)?);
    }
    let others = found.pop().unwrap_or_default();
    Ok((found.pop().unwrap_or_default(), others))
}

async fn store(
    app: &App,
    order: &Txid,
    parent: &[u8],
    child: &[u8],
    rate: u64,
    tip: u64,
    spends: &[(Txid, u32)],
) -> anyhow::Result<()> {
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE orders SET parent = $2, child = $3, fee_rate = $4, child_height = $5 WHERE txid = $1")
        .bind(order.as_slice())
        .bind(parent)
        .bind(child)
        .bind(i64::try_from(rate)?)
        .bind(i64::try_from(tip)?)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM child_inputs WHERE order_txid = $1")
        .bind(order.as_slice())
        .execute(&mut *tx)
        .await?;
    for (txid, vout) in spends {
        sqlx::query(
            "INSERT INTO child_inputs (txid, vout, order_txid) VALUES ($1, $2, $3) \
             ON CONFLICT (txid, vout) DO UPDATE SET order_txid = EXCLUDED.order_txid",
        )
        .bind(txid.as_slice())
        .bind(i32::try_from(*vout)?)
        .bind(order.as_slice())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Everything is signed and only our own money is missing. The transfers say so.
async fn unfunded(app: &App, order: &Txid) -> anyhow::Result<()> {
    sqlx::query("UPDATE orders SET unfunded = true WHERE txid = $1")
        .bind(order.as_slice())
        .execute(&app.db)
        .await?;
    for (id, direction, ..) in transfers_of(app, order).await? {
        let change = Change {
            status: "on_hold",
            step: (direction == "withdrawal").then_some("approved"),
            reason: Some("fee_wallet_empty"),
            detail: "Approved and signed. Waiting for our wallet that pays the Bitcoin fee. The money is safe.",
            ..Change::default()
        };
        let mut tx = app.db.begin().await?;
        state::apply(&mut tx, id, change).await?;
        tx.commit().await?;
    }
    Ok(())
}

async fn transfers_of(app: &App, order: &Txid) -> sqlx::Result<Vec<(Uuid, String, i64, i64)>> {
    sqlx::query_as(
        "SELECT id, direction, COALESCE(sent, amount), fee FROM transfers \
         WHERE (direction = 'withdrawal' AND dest_tx = $1) OR (direction = 'deposit' AND refund_tx = $1)",
    )
    .bind(order.as_slice())
    .fetch_all(&app.db)
    .await
}

/// The payout is in the mempool or in a block.
async fn sent(app: &App, order: &Txid, height: Option<i64>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE orders SET state = 'broadcast', unfunded = false, height = $2, broadcast_at = COALESCE(broadcast_at, now()) \
         WHERE txid = $1 AND state <> 'done'",
    )
    .bind(order.as_slice())
    .bind(height)
    .execute(&app.db)
    .await?;
    for (id, direction, ..) in transfers_of(app, order).await? {
        let withdrawal = direction == "withdrawal";
        let change = Change {
            status: if withdrawal { "settling" } else { "refunding" },
            step: withdrawal.then_some(if height.is_some() {
                "confirming"
            } else {
                "broadcast"
            }),
            detail: if height.is_some() {
                "In a Bitcoin block, waiting for more on top of it."
            } else {
                "Sent on Bitcoin, waiting for a block."
            },
            dest_height: height.filter(|_| withdrawal),
            refund_height: height.filter(|_| !withdrawal),
            ..Change::default()
        };
        let mut tx = app.db.begin().await?;
        state::apply(&mut tx, id, change).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// The payout is final. `settled` when the bridge knows too.
async fn paid(app: &App, order: &Txid, height: Option<i64>, settled: bool) -> anyhow::Result<()> {
    for (id, direction, sats, fee) in transfers_of(app, order).await? {
        let withdrawal = direction == "withdrawal";
        let change = Change {
            status: if withdrawal { "completed" } else { "refunded" },
            detail: if withdrawal {
                "Paid on Bitcoin."
            } else {
                "Returned on Bitcoin."
            },
            received: Some(if withdrawal {
                (sats - fee).max(0)
            } else {
                sats
            }),
            dest_height: height.filter(|_| withdrawal),
            refund_height: height.filter(|_| !withdrawal),
            ..Change::default()
        };
        let mut tx = app.db.begin().await?;
        state::apply(&mut tx, id, change).await?;
        tx.commit().await?;
    }
    sqlx::query("UPDATE orders SET state = $2, height = COALESCE($3, height) WHERE txid = $1")
        .bind(order.as_slice())
        .bind(if settled { "done" } else { "mined" })
        .bind(height)
        .execute(&app.db)
        .await?;
    Ok(())
}
