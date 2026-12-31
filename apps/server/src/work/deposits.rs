//! Into Stellar: watch the addresses, credit what guardians attested, sweep what was credited.

use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use uuid::Uuid;

use super::state::{self, Change};
use super::submit::{self, Submitted};
use crate::App;
use crate::chain::{
    Bridge, Call, ChainError, Coin, Deposit, DepositState, FeeWallet, Output, Terms, Tip,
};
use crate::model;
use crate::work::{scan, signed};

/// Deposits older than this are never credited.
pub const FRESH_BLOCKS: i64 = 1_008;
/// Deposits older than this are moved into the vault.
const RELOCATE_AFTER_BLOCKS: i64 = 432;
const RELOCATE_AT_ONCE: i64 = 10;
/// Deposits brought up to date in one pass, the longest unvisited first.
const DEPOSITS_PER_PASS: i64 = 200;
/// Addresses looked up in the mempool in one pass, and how long after a transfer was made.
const MEMPOOL_PER_PASS: i64 = 10;
const MEMPOOL_HOURS: i32 = 6;
const CREDITS_PER_PASS: i64 = 50;
/// A deposit coin older than this is left for its depositor.
const SPENDABLE_BLOCKS: i64 = 1_000;
/// The largest coins offered to a payout.
const COINS_PER_PAYOUT: i64 = 500;

/// Reads the bridge and the Bitcoin tip and keeps them, so that the API can answer and say how old it is.
pub async fn snapshot(app: &App) -> anyhow::Result<()> {
    let tip = app.chains.bitcoin_tip().await;
    if let Ok(tip) = &tip {
        keep(app, "bitcoin", &json!(tip)).await?;
    }
    let bridge = app.chains.bridge().await?;
    keep(app, "bridge", &json!(bridge)).await?;
    signed::credits(app).await?;
    let tip = tip?;
    // Until the blocks are read, what we hold is not known, and no number is better than a wrong one.
    if scan::caught_up(app, tip.height).await? {
        fee_wallet(app).await?;
        reserves(app, &bridge, tip).await?;
    }
    Ok(())
}

async fn fee_wallet(app: &App) -> anyhow::Result<()> {
    let wallet = app.chains.wallet();
    let wallet = FeeWallet {
        sats: fee_balance(app).await?,
        address: wallet.address,
        needed_sats: wallet.needed_sats,
    };
    if wallet.missing() > 0 {
        tracing::warn!(address = %wallet.address, missing_sats = wallet.missing(), "the fee wallet needs funds");
    }
    keep(app, "fee_wallet", &json!(wallet)).await?;
    Ok(())
}

/// What the fee wallet can spend.
pub async fn fee_balance(app: &App) -> anyhow::Result<u64> {
    let (_, script) = scan::our_scripts(app).await?;
    let tip = i64::try_from(app.chains.bitcoin_tip().await?.height)?;
    let sats: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(sats), 0)::bigint FROM coins WHERE script = $1 AND spent_height IS NULL \
         AND (NOT coinbase OR height <= $2)",
    )
    .bind(script)
    .bind(tip + 1 - scan::MATURITY)
    .fetch_one(&app.db)
    .await?;
    Ok(u64::try_from(sats)?)
}

async fn keep(app: &App, name: &str, value: &serde_json::Value) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO snapshots (name, value) VALUES ($1, $2) \
         ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, observed_at = now()",
    )
    .bind(name)
    .bind(Json(value))
    .execute(&app.db)
    .await?;
    Ok(())
}

/// What is held on Bitcoin against what is owed. A side that cannot be read leaves the old report in place, which
/// then ages.
async fn reserves(app: &App, bridge: &Bridge, tip: Tip) -> anyhow::Result<()> {
    // The vault and the deposit addresses, from the blocks. A coin counts until a block spends it.
    let (vault, _) = scan::our_scripts(app).await?;
    let locked: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(sats), 0)::bigint FROM coins c WHERE spent_height IS NULL \
         AND (script = ANY($1) OR EXISTS (SELECT 1 FROM deposit_addresses a WHERE a.script = c.script))",
    )
    .bind(&vault)
    .fetch_one(&app.db)
    .await?;
    let locked = u64::try_from(locked)?;
    let held: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT a.address FROM coins c JOIN deposit_addresses a ON a.script = c.script \
         WHERE c.spent_height IS NULL LIMIT 500",
    )
    .fetch_all(&app.db)
    .await?;
    let mut addresses = bridge.vault_addresses.clone();
    addresses.extend(held);
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(sats), 0)::bigint FROM deposits WHERE state = 'seen' AND height <= $1",
    )
    .bind(i64::try_from(tip.height)? - i64::from(bridge.confirmations) + 1)
    .fetch_one(&app.db)
    .await?;
    let owed = |direction: &'static str, status: &'static str| {
        let db = app.db.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT COALESCE(SUM(GREATEST(sent - fee, 0)), 0)::bigint FROM transfers \
                 WHERE asset = 'btc' AND direction = $1 AND status = ANY(string_to_array($2, ',')) AND dest_tx IS NOT NULL \
                 AND NOT EXISTS (SELECT 1 FROM coins c WHERE c.spent_by = transfers.dest_tx)",
            )
            .bind(direction)
            .bind(status)
            .fetch_one(&db)
            .await
        }
    };
    let withdrawals = owed("withdrawal", "authorizing,settling,on_hold").await?;
    let refunds: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(sent), 0)::bigint FROM transfers WHERE direction = 'deposit' AND status = 'refunding' \
         AND NOT EXISTS (SELECT 1 FROM coins c WHERE c.spent_by = transfers.refund_tx)",
    )
    .fetch_one(&app.db)
    .await?;
    let due = bridge
        .issued_sats
        .saturating_add(u64::try_from(waiting + withdrawals + refunds)?);
    let amount = |sats: i64, decimals| model::amount(sats, decimals);
    keep(
        app,
        "reserves",
        &json!({
            "asset": "btc",
            "external_chain": app.config.bitcoin.chain(),
            "status": if locked >= due { "covered" } else { "short" },
            "locked": {
                "amount": amount(i64::try_from(locked)?, 8),
                "height": tip.height,
                "observed_at": model::rfc3339(time::OffsetDateTime::now_utc()),
                "addresses": addresses,
            },
            "issued": {
                "amount": amount(i64::try_from(bridge.issued_sats)?, 7),
                "height": bridge.ledger,
                "observed_at": model::rfc3339(time::OffsetDateTime::now_utc()),
                "contract": bridge.token_contract,
            },
            "in_transit": {
                "deposits": amount(waiting, 8),
                "withdrawals": amount(withdrawals, 8),
            },
        }),
    )
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Address {
    id: i32,
    address: String,
    recipient: String,
}

const ADDRESS: &str = "SELECT id, address, recipient FROM deposit_addresses WHERE id = $1";

/// Brings the transfers of known deposits up to date, and peeks into the mempool for those just made.
pub async fn watch(app: &App) -> anyhow::Result<()> {
    let bridge = app.chains.bridge().await?;
    let tip = i64::try_from(app.chains.bitcoin_tip().await?.height)?;
    let due: Vec<(Vec<u8>, i32, i32)> = sqlx::query_as(
        "SELECT txid, vout, address_id FROM deposits WHERE state = 'seen' AND NOT parked \
         ORDER BY looked_at NULLS FIRST, first_seen LIMIT $1",
    )
    .bind(DEPOSITS_PER_PASS)
    .fetch_all(&app.db)
    .await?;
    let mut failed = None;
    for (txid, vout, address) in due {
        sqlx::query("UPDATE deposits SET looked_at = now() WHERE txid = $1 AND vout = $2")
            .bind(&txid)
            .bind(vout)
            .execute(&app.db)
            .await?;
        let address: Address = sqlx::query_as(ADDRESS)
            .bind(address)
            .fetch_one(&app.db)
            .await?;
        // One that cannot be read must not hide the others.
        if let Err(error) = see(app, &bridge, tip, &address, &txid, vout).await {
            failed = Some(error);
        }
    }
    if let Err(error) = mempool(app, &bridge, tip).await {
        failed = Some(error);
    }
    let overdue: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transfers WHERE status = 'awaiting_funds' AND direction = 'deposit' \
         AND source_tx IS NULL AND expires_at < now() LIMIT 500",
    )
    .fetch_all(&app.db)
    .await?;
    for id in overdue {
        expire(app, id).await?;
    }
    failed.map_or(Ok(()), Err)
}

/// Only for the word "seen" before the first block. A flood of addresses delays that and nothing else.
async fn mempool(app: &App, bridge: &Bridge, tip: i64) -> anyhow::Result<()> {
    let waiting: Vec<i32> = sqlx::query_scalar(
        "SELECT a.id FROM deposit_addresses a WHERE EXISTS (SELECT 1 FROM transfers t \
         WHERE t.deposit_address_id = a.id AND t.created_at > now() - $1 * interval '1 hour' \
         AND (t.status = 'awaiting_funds' OR t.step = 'seen')) ORDER BY a.looked_at NULLS FIRST, a.id LIMIT $2",
    )
    .bind(MEMPOOL_HOURS)
    .bind(MEMPOOL_PER_PASS)
    .fetch_all(&app.db)
    .await?;
    for id in waiting {
        sqlx::query("UPDATE deposit_addresses SET looked_at = now() WHERE id = $1")
            .bind(id)
            .execute(&app.db)
            .await?;
        let address: Address = sqlx::query_as(ADDRESS).bind(id).fetch_one(&app.db).await?;
        let outputs = app.chains.outputs(&address.address).await?;
        // One that was waiting and is no longer anywhere. This comes first: a wallet that raises its fee replaces the
        // transaction, and the new one takes the transfer of the old one.
        let unmined: Vec<(Vec<u8>, i32)> = sqlx::query_as(
            "SELECT txid, vout FROM deposits WHERE address_id = $1 AND state = 'seen' AND height IS NULL",
        )
        .bind(address.id)
        .fetch_all(&app.db)
        .await?;
        for (txid, vout) in unmined {
            if !outputs
                .iter()
                .any(|o| o.txid.as_slice() == txid && i32::try_from(o.vout) == Ok(vout))
            {
                let mut tx = app.db.begin().await?;
                dropped(&mut tx, &txid, vout).await?;
                tx.commit().await?;
            }
        }
        for output in outputs.iter().filter(|o| o.height.is_none()) {
            let vout = i32::try_from(output.vout)?;
            sqlx::query(
                "INSERT INTO deposits (txid, vout, address_id, sats) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (txid, vout) DO UPDATE SET state = 'seen' WHERE deposits.state = 'gone'",
            )
            .bind(output.txid.as_slice())
            .bind(vout)
            .bind(address.id)
            .bind(i64::try_from(output.sats)?)
            .execute(&app.db)
            .await?;
            see(app, bridge, tip, &address, &output.txid, vout).await?;
        }
    }
    Ok(())
}

pub async fn expire(app: &App, id: Uuid) -> anyhow::Result<()> {
    let mut tx = app.db.begin().await?;
    let change = Change {
        status: "expired",
        detail: "No funds arrived in time.",
        ..Change::default()
    };
    state::apply(&mut tx, id, change).await?;
    tx.commit().await?;
    Ok(())
}

/// Bitcoin no longer has a deposit that was not credited yet.
pub async fn dropped(db: &mut sqlx::PgConnection, txid: &[u8], vout: i32) -> anyhow::Result<()> {
    let gone = sqlx::query("UPDATE deposits SET state = 'gone', height = NULL WHERE txid = $1 AND vout = $2 AND state = 'seen'")
        .bind(txid)
        .bind(vout)
        .execute(&mut *db)
        .await?;
    if gone.rows_affected() == 0 {
        return Ok(());
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transfers WHERE direction = 'deposit' AND source_tx = $1 AND source_index = $2",
    )
    .bind(txid)
    .bind(vout)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = id {
        let change = Change {
            status: "awaiting_funds",
            reason: Some("source_transaction_dropped"),
            detail: "Bitcoin no longer shows the transaction.",
            ..Change::default()
        };
        state::apply(&mut *db, id, change).await?;
        let announced = sqlx::query(
            "UPDATE transfers SET expires_at = COALESCE(expires_at, now() + interval '1 day') \
             WHERE id = $1 AND client_id <> 0",
        )
        .bind(id)
        .execute(&mut *db)
        .await?;
        // A wallet that pays again does it with another transaction. A transfer that nobody announced is about this
        // output and no other.
        if announced.rows_affected() == 1 {
            forget(db, id).await?;
        }
    }
    Ok(())
}

/// Takes its output from a transfer, which then waits for another one.
async fn forget(db: &mut sqlx::PgConnection, id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE transfers SET source_tx = NULL, source_index = NULL, source_height = NULL, sent = NULL, \
         message_id = NULL, refund_tx = NULL, refund_height = NULL WHERE id = $1",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

/// Too small to ever be credited, at any depth.
fn below_minimum(refund_blocks: u32) -> String {
    format!(
        "Smaller than the smallest deposit. It is not sent back for you: your refund key takes it after {refund_blocks} blocks."
    )
}

/// Moves the transfer of one deposit.
async fn see(
    app: &App,
    bridge: &Bridge,
    tip: i64,
    address: &Address,
    txid: &[u8],
    vout: i32,
) -> anyhow::Result<()> {
    let row: Option<(i64, Option<i64>, bool)> = sqlx::query_as(
        "SELECT d.sats, d.height, COALESCE(c.coinbase, false) FROM deposits d \
         LEFT JOIN coins c ON c.txid = d.txid AND c.vout = d.vout \
         WHERE d.txid = $1 AND d.vout = $2 AND d.state = 'seen'",
    )
    .bind(txid)
    .bind(vout)
    .fetch_optional(&app.db)
    .await?;
    let Some((sats, height, coinbase)) = row else {
        return Ok(());
    };
    let output = Output {
        txid: model::bytes32(txid),
        vout: u32::try_from(vout)?,
        sats: u64::try_from(sats)?,
        height: height.map(u64::try_from).transpose()?,
    };
    let confirmations = height.map_or(0, |h| tip - h + 1);
    let mut needed = i64::from(bridge.confirmations);
    // The guardians wait as long: before that, no payout could spend the coin.
    if coinbase {
        needed = needed.max(scan::MATURITY);
    }
    let enough = confirmations >= needed;
    // Asked only once it matters, and before the database transaction starts.
    let account = if enough {
        Some(app.chains.account(&address.recipient).await?)
    } else {
        None
    };

    let mut tx = app.db.begin().await?;
    // Undone by the scan since it was read.
    let state: Option<String> = sqlx::query_scalar(
        "SELECT state FROM deposits WHERE txid = $1 AND vout = $2 AND height IS NOT DISTINCT FROM $3 FOR UPDATE",
    )
    .bind(txid)
    .bind(vout)
    .bind(height)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(state) = state else {
        return Ok(());
    };
    // Neither of these ever changes back.
    if enough && (output.sats < bridge.minimum_sats || confirmations > FRESH_BLOCKS) {
        sqlx::query("UPDATE deposits SET parked = true WHERE txid = $1 AND vout = $2")
            .bind(txid)
            .bind(vout)
            .execute(&mut *tx)
            .await?;
    }
    let fee = model::fee_sats(bridge, sats);
    let mined = height.is_some();
    let id = transfer_of(&mut tx, bridge, address, txid, vout, (sats, fee), mined).await?;
    if state == "seen" {
        let step = if height.is_some() {
            "confirming"
        } else {
            "seen"
        };
        let below_minimum = below_minimum(bridge.refund_blocks);
        let (status, reason, detail) = match account {
            _ if output.sats < bridge.minimum_sats => {
                ("on_hold", Some("below_minimum"), below_minimum.as_str())
            }
            None => (
                "confirming",
                None,
                "Seen on Bitcoin, waiting for confirmations.",
            ),
            _ if confirmations > FRESH_BLOCKS => {
                ("on_hold", Some("too_old"), "Too old to be credited.")
            }
            Some(a) if !a.exists => (
                "on_hold",
                Some("account_missing"),
                "The Stellar account does not exist yet.",
            ),
            Some(a) if !a.trusts_token => (
                "action_required",
                Some("trustline_missing"),
                "The recipient has to accept the asset first.",
            ),
            _ if bridge.credits_stop.is_some() => {
                ("on_hold", Some("stopped"), "Deposits are stopped.")
            }
            _ if output.sats > bridge.issue_available_sats => (
                "on_hold",
                Some("limit_reached"),
                "Waiting for room under the issuing limit.",
            ),
            _ => (
                "authorizing",
                None,
                "Final on Bitcoin, guardians are checking and signing.",
            ),
        };
        let step = match status {
            "confirming" => Some(step),
            "authorizing" => Some("attesting"),
            _ => None,
        };
        // Once the credit is sent the transfer waits for Stellar and not for us.
        let sent: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM chain_txs WHERE purpose = $1 AND state = 'open')",
        )
        .bind(credit_purpose(&output.txid, output.vout))
        .fetch_one(&mut *tx)
        .await?;
        if sent {
            tx.commit().await?;
            return Ok(());
        }
        let change = Change {
            status,
            step,
            reason,
            detail,
            sent: Some(sats),
            fee: Some(fee),
            source: Some((output.txid.to_vec(), vout)),
            source_height: height,
            message_id: Some(message_id(&output.txid, output.vout)),
            ..Change::default()
        };
        state::apply(&mut tx, id, change).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub fn credit_purpose(txid: &[u8; 32], vout: u32) -> String {
    format!("credit:{}:{vout}", hex::encode(txid))
}

/// The bridge's key of a deposit: the hash of the outpoint.
pub fn message_id(txid: &[u8; 32], vout: u32) -> Vec<u8> {
    Sha256::new()
        .chain_update(txid)
        .chain_update(vout.to_le_bytes())
        .finalize()
        .to_vec()
}

/// The transfer of an output: the one that already has it, else the announced one if nothing arrived for it that
/// counts, else a new one. The unique index on the source makes a second one impossible.
async fn transfer_of(
    db: &mut sqlx::PgConnection,
    bridge: &Bridge,
    address: &Address,
    txid: &[u8],
    vout: i32,
    (sats, fee): (i64, i64),
    mined: bool,
) -> anyhow::Result<Uuid> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM transfers WHERE direction = 'deposit' AND source_tx = $1 AND source_index = $2",
    )
    .bind(txid)
    .bind(vout)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = found {
        return Ok(id);
    }
    if u64::try_from(sats)? >= bridge.minimum_sats {
        displace(&mut *db, bridge, address, mined).await?;
    }
    let waiting: Option<Uuid> = sqlx::query_scalar(
        "UPDATE transfers SET source_tx = $2, source_index = $3 WHERE id = (SELECT id FROM transfers \
         WHERE deposit_address_id = $1 AND client_id <> 0 AND source_tx IS NULL \
         ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id",
    )
    .bind(address.id)
    .bind(txid)
    .bind(vout)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = waiting {
        return Ok(id);
    }
    unannounced(db, address, txid, vout, sats, fee).await
}

/// Takes an output out of the announced transfer before one that counts more arrives: one that is too small to ever be
/// credited, or one that no block has when the new one is in a block. A person paid too little by mistake or raised the
/// fee, or somebody else paid on purpose. It gets a transfer of its own that starts where this one was.
async fn displace(
    db: &mut sqlx::PgConnection,
    bridge: &Bridge,
    address: &Address,
    mined: bool,
) -> anyhow::Result<()> {
    // The deposit is locked before its transfer, as everywhere else.
    let lesser: Option<Lesser> = sqlx::query_as(
        "SELECT t.id, t.status, t.step, t.reason, t.fee, t.source_height, t.refund_tx, t.refund_height, \
         d.txid, d.vout, d.sats FROM deposits d \
         JOIN transfers t ON t.source_tx = d.txid AND t.source_index = d.vout \
         WHERE t.deposit_address_id = $1 AND t.client_id <> 0 AND t.status NOT IN ('completed','refunded') \
         AND ((d.state IN ('seen','refused') AND d.sats < $2) OR (d.state = 'seen' AND d.height IS NULL AND $3)) \
         LIMIT 1 FOR UPDATE OF d",
    )
    .bind(address.id)
    .bind(i64::try_from(bridge.minimum_sats)?)
    .bind(mined)
    .fetch_optional(&mut *db)
    .await?;
    let Some(s) = lesser else {
        return Ok(());
    };
    forget(&mut *db, s.id).await?;
    let id = unannounced(&mut *db, address, &s.txid, s.vout, s.sats, s.fee).await?;
    let change = Change {
        status: &s.status,
        step: s.step.as_deref(),
        reason: s.reason.as_deref(),
        detail: "Another payment to the address took the transfer this one had.",
        sent: Some(s.sats),
        source_height: s.source_height,
        refund_tx: s.refund_tx,
        refund_height: s.refund_height,
        message_id: Some(message_id(&model::bytes32(&s.txid), u32::try_from(s.vout)?)),
        ..Change::default()
    };
    state::apply(db, id, change).await?;
    Ok(())
}

/// An output that has to give way, and what is known of it.
#[derive(sqlx::FromRow)]
struct Lesser {
    id: Uuid,
    status: String,
    step: Option<String>,
    reason: Option<String>,
    fee: i64,
    source_height: Option<i64>,
    refund_tx: Option<Vec<u8>>,
    refund_height: Option<i64>,
    txid: Vec<u8>,
    vout: i32,
    sats: i64,
}

/// A transfer for an output nobody announced. It belongs to client 0, whose keys no caller can use.
async fn unannounced(
    db: &mut sqlx::PgConnection,
    address: &Address,
    txid: &[u8],
    vout: i32,
    sats: i64,
    fee: i64,
) -> anyhow::Result<Uuid> {
    let id = Uuid::now_v7();
    let key = format!("btc:{}:{vout}", hex::encode(txid));
    sqlx::query(
        "INSERT INTO transfers (id, client_id, idempotency_key, request_hash, direction, status, amount, fee, \
         stellar_address, deposit_address_id, source_chain_name, source_tx, source_index) \
         VALUES ($1, 0, $2, ''::bytea, 'deposit', 'awaiting_funds', $3, $4, $5, $6, 'bitcoin', $7, $8)",
    )
    .bind(id)
    .bind(key)
    .bind(sats)
    .bind(fee)
    .bind(&address.recipient)
    .bind(address.id)
    .bind(txid)
    .bind(vout)
    .execute(&mut *db)
    .await?;
    state::record(
        db,
        id,
        1,
        "awaiting_funds",
        None,
        None,
        "A deposit to the address.",
        None,
    )
    .await?;
    Ok(id)
}

/// A deposit with everything the bridge needs to credit it.
#[derive(sqlx::FromRow)]
pub struct Open {
    pub txid: Vec<u8>,
    pub vout: i32,
    pub sats: i64,
    pub height: Option<i64>,
    pub version: i64,
    pub recipient: String,
    pub salt: i64,
    pub refund: Vec<u8>,
}

pub const OPEN: &str = "SELECT d.txid, d.vout, d.sats, d.height, a.version, a.recipient, a.salt, a.refund \
     FROM deposits d JOIN deposit_addresses a ON a.id = d.address_id WHERE d.state = 'seen'";

impl Open {
    pub fn deposit(&self) -> anyhow::Result<Deposit> {
        Ok(Deposit {
            txid: model::bytes32(&self.txid),
            vout: u32::try_from(self.vout)?,
            sats: u64::try_from(self.sats)?,
            terms: Terms {
                version: u32::try_from(self.version)?,
                to: self.recipient.clone(),
                salt: u32::try_from(self.salt)?,
                refund: self.refund.clone(),
            },
        })
    }
}

/// What a payout may spend: coins of the vault, and of deposit addresses whose deposit the bridge has and that are
/// still young enough, the largest first.
pub async fn spendable(app: &App) -> anyhow::Result<Vec<Coin>> {
    let (vault, _) = scan::our_scripts(app).await?;
    let tip = i64::try_from(app.chains.bitcoin_tip().await?.height)?;
    let rows: Vec<(Vec<u8>, i32, i64)> = sqlx::query_as(
        "SELECT c.txid, c.vout, c.sats FROM coins c WHERE c.spent_height IS NULL \
         AND (NOT c.coinbase OR c.height <= $4) AND (c.script = ANY($1) \
         OR EXISTS (SELECT 1 FROM deposits d WHERE d.txid = c.txid AND d.vout = c.vout \
         AND d.state IN ('credited','refused') AND NOT d.relocated AND d.height > $2)) \
         ORDER BY c.sats DESC, c.height, c.txid LIMIT $3",
    )
    .bind(vault)
    .bind(tip - SPENDABLE_BLOCKS)
    .bind(COINS_PER_PAYOUT)
    .bind(tip + 1 - scan::MATURITY)
    .fetch_all(&app.db)
    .await?;
    coins(rows)
}

pub fn coins(rows: Vec<(Vec<u8>, i32, i64)>) -> anyhow::Result<Vec<Coin>> {
    rows.into_iter()
        .map(|(txid, vout, sats)| {
            Ok(Coin {
                txid: model::bytes32(&txid),
                vout: u32::try_from(vout)?,
                sats: u64::try_from(sats)?,
            })
        })
        .collect()
}

/// Credits deposits that a quorum attested, and learns what happened to the others.
pub async fn credit(app: &App) -> anyhow::Result<()> {
    let bridge = app.chains.bridge().await?;
    // Only those the bridge could take now, so that the others never stand in their way.
    let tip = i64::try_from(app.chains.bitcoin_tip().await?.height)?;
    let proven = i64::try_from(bridge.light_height)? + 1 - i64::from(bridge.confirmations);
    let open: Vec<Open> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{OPEN} AND d.sats >= $1 AND d.height BETWEEN $2 AND $3 AND (SELECT count(*) FROM attestations s \
         WHERE s.txid = d.txid AND s.vout = d.vout AND s.guardian_set = $4) >= $5 \
         ORDER BY d.credit_looked_at NULLS FIRST, d.first_seen LIMIT $6"
    )))
    .bind(i64::try_from(bridge.minimum_sats)?)
    .bind(tip - FRESH_BLOCKS + 1)
    .bind(proven)
    .bind(i64::from(bridge.guardian_set))
    .bind(i64::from(bridge.guardian_threshold))
    .bind(CREDITS_PER_PASS)
    .fetch_all(&app.db)
    .await?;
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let mut sending = false;
    for row in open {
        sqlx::query("UPDATE deposits SET credit_looked_at = now() WHERE txid = $1 AND vout = $2")
            .bind(&row.txid)
            .bind(row.vout)
            .execute(&app.db)
            .await?;
        let deposit = row.deposit()?;
        let purpose = credit_purpose(&deposit.txid, deposit.vout);
        // Ours, if it is applied, needs no answer from a server that may not have seen it yet.
        let ours = submit::applied(app, &purpose).await?;
        let state = match ours {
            Some(_) => DepositState::Credited,
            None => {
                let state = app.chains.deposit_state(&deposit.txid, deposit.vout);
                state.await?
            }
        };
        match state {
            DepositState::Credited => {
                credited(app, &row.txid, row.vout, ours).await?;
                continue;
            }
            DepositState::Refused => {
                refused(app, &row.txid, row.vout, None).await?;
                continue;
            }
            DepositState::Open => {}
        }
        // One transaction at a time, so one credit per pass.
        if sending || bridge.credits_stop.is_some() {
            continue;
        }
        let signed: Vec<(i64, Vec<u8>, Vec<u8>)> = sqlx::query_as(
            "SELECT expiry, key, signature FROM attestations WHERE txid = $1 AND vout = $2 AND guardian_set = $3 \
             AND expiry > $4 ORDER BY expiry DESC, key",
        )
        .bind(&row.txid)
        .bind(row.vout)
        .bind(i64::from(bridge.guardian_set))
        .bind(now + 60)
        .fetch_all(&app.db)
        .await?;
        let needed = usize::try_from(bridge.guardian_threshold)?;
        let quorum = signed
            .chunk_by(|a, b| a.0 == b.0)
            .find(|group| group.len() >= needed);
        let Some(group) = quorum else { continue };
        let call = Call::Credit {
            guardian_set: bridge.guardian_set,
            expiry: u64::try_from(group[0].0)?,
            signatures: group
                .iter()
                .take(needed)
                .map(|(_, k, s)| (k.clone(), s.clone()))
                .collect(),
            deposit,
        };
        match submit::call(app, &purpose, &call).await {
            Ok(Submitted::Applied(hash)) => {
                credited(app, &row.txid, row.vout, Some(hash.to_vec())).await?;
                sending = true;
            }
            Ok(Submitted::Pending) => {
                sending = true;
                issuing(app, &row.txid, row.vout, &purpose).await?;
            }
            Ok(Submitted::Nothing) => {}
            // The bridge refuses this one for now. The others still get their turn.
            Err(error) if matches!(error.downcast_ref(), Some(ChainError::Refused(_))) => {
                tracing::warn!(%purpose, %error, "credit refused");
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The credit is on its way.
async fn issuing(app: &App, txid: &[u8], vout: i32, purpose: &str) -> anyhow::Result<()> {
    let mut db = app.db.begin().await?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM chain_txs WHERE purpose = $1 AND state = 'open')",
    )
    .bind(purpose)
    .fetch_one(&mut *db)
    .await?;
    if open && let Some((id, ..)) = transfer_at(&mut db, txid, vout).await? {
        let change = Change {
            status: "settling",
            step: Some("issuing"),
            detail: "Sent to Stellar, waiting for the ledger.",
            ..Change::default()
        };
        state::apply(&mut db, id, change).await?;
    }
    db.commit().await?;
    Ok(())
}

async fn transfer_at(
    db: &mut sqlx::PgConnection,
    txid: &[u8],
    vout: i32,
) -> sqlx::Result<Option<(Uuid, i64, i64, String)>> {
    sqlx::query_as(
        "SELECT id, COALESCE(sent, amount), fee, status FROM transfers \
         WHERE direction = 'deposit' AND source_tx = $1 AND source_index = $2",
    )
    .bind(txid)
    .bind(vout)
    .fetch_optional(db)
    .await
}

/// The bridge says it minted. `tx` is the Stellar transaction, when we know it.
pub async fn credited(
    app: &App,
    txid: &[u8],
    vout: i32,
    tx: Option<Vec<u8>>,
) -> anyhow::Result<()> {
    // Minted, but which transaction did it is not known yet: ours is still unresolved, or somebody else sent one.
    // The bridge's event names it, and a transfer is not completed without it.
    if tx.is_none() {
        return Ok(());
    }
    let mut db = app.db.begin().await?;
    sqlx::query("UPDATE deposits SET state = 'credited' WHERE txid = $1 AND vout = $2 AND state <> 'refused'")
        .bind(txid)
        .bind(vout)
        .execute(&mut *db)
        .await?;
    if let Some((id, sats, fee, status)) = transfer_at(&mut db, txid, vout).await? {
        if state::over(&status) {
            // Learned the transaction after the fact.
            sqlx::query("UPDATE transfers SET dest_tx = COALESCE(dest_tx, $2) WHERE id = $1")
                .bind(id)
                .bind(tx)
                .execute(&mut *db)
                .await?;
        } else {
            let received = (sats / model::SATS_PER_UNIT * model::SATS_PER_UNIT - fee).max(0);
            let change = Change {
                status: "completed",
                detail: "Issued on Stellar.",
                received: Some(received),
                dest_tx: tx,
                ..Change::default()
            };
            state::apply(&mut db, id, change).await?;
        }
    }
    db.commit().await?;
    Ok(())
}

/// The bridge recorded the way back. `order` is the Bitcoin transaction that pays it.
pub async fn refused(
    app: &App,
    txid: &[u8],
    vout: i32,
    order: Option<&[u8]>,
) -> anyhow::Result<()> {
    let mut db = app.db.begin().await?;
    sqlx::query("UPDATE deposits SET state = 'refused' WHERE txid = $1 AND vout = $2")
        .bind(txid)
        .bind(vout)
        .execute(&mut *db)
        .await?;
    let minimum = app.chains.bridge().await?.minimum_sats;
    if let Some((id, sats, ..)) = transfer_at(&mut db, txid, vout).await? {
        // Anybody can record the refund of a deposit too small to be worth a miner's fee, and we do not send it.
        if u64::try_from(sats)? >= minimum {
            let change = Change {
                status: "refunding",
                detail: "The deposit is being sent back.",
                refund_tx: order.map(<[u8]>::to_vec),
                ..Change::default()
            };
            state::apply(&mut db, id, change).await?;
        }
        // The order can be learned after the state. A later one replaces it: the bridge writes another only when the
        // one before lost its coin.
        sqlx::query("UPDATE transfers SET refund_tx = COALESCE($2, refund_tx) WHERE id = $1")
            .bind(id)
            .bind(order)
            .execute(&mut *db)
            .await?;
    }
    db.commit().await?;
    Ok(())
}

/// Moves old credited deposits into the vault.
pub async fn relocate(app: &App) -> anyhow::Result<()> {
    let tip = i64::try_from(app.chains.bitcoin_tip().await?.height)?;
    let rows: Vec<Open> = sqlx::query_as(
        "SELECT d.txid, d.vout, d.sats, d.height, a.version, a.recipient, a.salt, a.refund FROM deposits d \
         JOIN deposit_addresses a ON a.id = d.address_id JOIN coins c ON c.txid = d.txid AND c.vout = d.vout \
         WHERE d.state = 'credited' AND NOT d.relocated AND c.spent_height IS NULL AND d.height <= $1 \
         ORDER BY d.looked_at NULLS FIRST, d.height, d.txid, d.vout LIMIT $2",
    )
    .bind(tip - RELOCATE_AFTER_BLOCKS)
    .bind(RELOCATE_AT_ONCE)
    .fetch_all(&app.db)
    .await?;
    let Some(first) = rows.first() else {
        return Ok(());
    };
    let purpose = format!("relocate:{}:{}", hex::encode(&first.txid), first.vout);
    let deposits = rows
        .iter()
        .map(Open::deposit)
        .collect::<anyhow::Result<Vec<_>>>()?;
    // Tried ones go to the back, so that a sweep the bridge refuses does not hold up the rest.
    for row in &rows {
        sqlx::query("UPDATE deposits SET looked_at = now() WHERE txid = $1 AND vout = $2")
            .bind(&row.txid)
            .bind(row.vout)
            .execute(&app.db)
            .await?;
    }
    let done = submit::call(app, &purpose, &Call::Relocate { deposits }).await?;
    if matches!(done, Submitted::Applied(_) | Submitted::Nothing) {
        for row in rows {
            sqlx::query("UPDATE deposits SET relocated = true WHERE txid = $1 AND vout = $2")
                .bind(row.txid)
                .bind(row.vout)
                .execute(&app.db)
                .await?;
        }
    }
    Ok(())
}
