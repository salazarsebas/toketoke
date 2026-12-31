//! Reads Bitcoin block by block and keeps what pays or spends our scripts. The work does not grow with the number of
//! deposit addresses.

use sqlx::PgConnection;

use super::deposits::{self, FRESH_BLOCKS};
use crate::App;
use crate::chain::{Block, Txid};

/// One pass stays well within a job's lease.
const BLOCKS_PER_PASS: usize = 12;
/// Bitcoin lets nobody spend a block reward before it has this many confirmations.
pub const MATURITY: i64 = 100;
/// Blocks remembered, far more than a reorganisation reaches.
const REMEMBERED: i64 = 300;
/// The reserve is not reported while the scan lags more than this.
const CLOSE_ENOUGH: u64 = 2;

/// The last block read.
pub async fn height(app: &App) -> sqlx::Result<Option<u64>> {
    let height: Option<i64> = sqlx::query_scalar("SELECT max(height) FROM blocks")
        .fetch_one(&app.db)
        .await?;
    Ok(height.and_then(|h| u64::try_from(h).ok()))
}

pub async fn caught_up(app: &App, tip: u64) -> sqlx::Result<bool> {
    Ok(height(app).await?.is_some_and(|h| h + CLOSE_ENOUGH >= tip))
}

/// The scripts of the vault's versions and of the fee wallet. Those of deposit addresses are in the database.
pub async fn our_scripts(app: &App) -> anyhow::Result<(Vec<Vec<u8>>, Vec<u8>)> {
    let bridge = app.chains.bridge().await?;
    let script = |address: &str| {
        app.chains
            .output_script(address)
            .ok_or_else(|| anyhow::anyhow!("an address of ours has no script"))
    };
    let vault = bridge
        .vault_addresses
        .iter()
        .map(|a| script(a))
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok((vault, script(&app.chains.wallet().address)?))
}

pub async fn scan(app: &App) -> anyhow::Result<()> {
    for _ in 0..BLOCKS_PER_PASS {
        if !step(app).await? {
            break;
        }
    }
    Ok(())
}

/// Takes the next block, or undoes the last one. False when there is nothing to do.
async fn step(app: &App) -> anyhow::Result<bool> {
    let last: Option<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT height, hash FROM blocks ORDER BY height DESC LIMIT 1")
            .fetch_optional(&app.db)
            .await?;
    let Some((height, hash)) = last else {
        start(app).await?;
        return Ok(true);
    };
    let height = u64::try_from(height)?;
    let Some(block) = app.chains.block(height + 1).await? else {
        // Nothing new, unless the chain got shorter or changed its last block.
        let now = app.chains.block_hash(height).await?;
        if now.is_some_and(|now| now.as_slice() == hash) {
            return Ok(false);
        }
        undo(app, height).await?;
        return Ok(true);
    };
    if block.prev.as_slice() != hash {
        undo(app, height).await?;
        return Ok(true);
    }
    take(app, height + 1, &block).await?;
    Ok(true)
}

/// Remembers the block to start after, and what the vault and the fee wallet held before it.
async fn start(app: &App) -> anyhow::Result<()> {
    let height = match app.chains.scan_start() {
        Some(height) => height,
        None => {
            tracing::warn!("no checkpoint in the deployment file, reading from recent blocks only");
            let tip = app.chains.bitcoin_tip().await?.height;
            tip.saturating_sub(u64::try_from(FRESH_BLOCKS)?)
        }
    };
    let hash = app
        .chains
        .block_hash(height)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Bitcoin has no block {height} to start at"))?;
    // Money sent to the fee wallet before the deployment would otherwise never be seen.
    let wallet = app.chains.wallet().address;
    let bridge = app.chains.bridge().await?;
    let mut db_coins = Vec::new();
    for address in bridge.vault_addresses.iter().chain([&wallet]) {
        let Some(script) = app.chains.output_script(address) else {
            continue;
        };
        for o in app.chains.outputs(address).await? {
            if let Some(at) = o.height.filter(|at| *at <= height) {
                let coinbase = app.chains.is_coinbase(&o.txid).await?;
                db_coins.push((o.txid, o.vout, script.clone(), o.sats, at, coinbase));
            }
        }
    }
    let mut tx = app.db.begin().await?;
    for (txid, vout, script, sats, at, coinbase) in db_coins {
        coin(&mut tx, &txid, vout, &script, sats, at, coinbase).await?;
    }
    sqlx::query("INSERT INTO blocks (height, hash) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(i64::try_from(height)?)
        .bind(hash.as_slice())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn coin(
    db: &mut PgConnection,
    txid: &Txid,
    vout: u32,
    script: &[u8],
    sats: u64,
    height: u64,
    coinbase: bool,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO coins (txid, vout, script, sats, height, coinbase) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (txid, vout) DO UPDATE SET height = EXCLUDED.height",
    )
    .bind(txid.as_slice())
    .bind(i32::try_from(vout)?)
    .bind(script)
    .bind(i64::try_from(sats)?)
    .bind(i64::try_from(height)?)
    .bind(coinbase)
    .execute(db)
    .await?;
    Ok(())
}

/// One block, in one database transaction.
async fn take(app: &App, height: u64, block: &Block) -> anyhow::Result<()> {
    let (mut ours, fee) = our_scripts(app).await?;
    ours.push(fee);
    let scripts: Vec<&[u8]> = block
        .txs
        .iter()
        .flat_map(|t| &t.outputs)
        .map(|(s, _)| s.as_slice())
        .collect();
    let number = i64::try_from(height)?;
    let mut tx = app.db.begin().await?;
    // Another worker that got here first wins.
    let claimed =
        sqlx::query("INSERT INTO blocks (height, hash) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(number)
            .bind(block.hash.as_slice())
            .execute(&mut *tx)
            .await?;
    if claimed.rows_affected() == 0 {
        return Ok(());
    }
    let addresses: Vec<(Vec<u8>, i32)> =
        sqlx::query_as("SELECT script, id FROM deposit_addresses WHERE script = ANY($1)")
            .bind(scripts)
            .fetch_all(&mut *tx)
            .await?;
    for t in &block.txs {
        // A block reward spends nothing, which is written as an outpoint of zeros.
        let coinbase = t.spends.iter().any(|(id, _)| *id == [0; 32]);
        for (vout, (script, sats)) in (0u32..).zip(&t.outputs) {
            let address = addresses
                .iter()
                .find(|(s, _)| s == script)
                .map(|(_, id)| *id);
            if address.is_none() && !ours.contains(script) {
                continue;
            }
            coin(&mut tx, &t.txid, vout, script, *sats, height, coinbase).await?;
            let Some(address) = address else {
                continue;
            };
            sqlx::query(
                "INSERT INTO deposits (txid, vout, address_id, sats, height) VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (txid, vout) DO UPDATE SET height = EXCLUDED.height, looked_at = NULL, \
                 state = CASE WHEN deposits.state = 'gone' THEN 'seen' ELSE deposits.state END",
            )
            .bind(t.txid.as_slice())
            .bind(i32::try_from(vout)?)
            .bind(address)
            .bind(i64::try_from(*sats)?)
            .bind(number)
            .execute(&mut *tx)
            .await?;
        }
    }
    for t in &block.txs {
        let (txids, vouts): (Vec<&[u8]>, Vec<i32>) = t
            .spends
            .iter()
            .filter_map(|(id, vout)| Some((id.as_slice(), i32::try_from(*vout).ok()?)))
            .unzip();
        sqlx::query(
            "UPDATE coins c SET spent_height = $3, spent_by = $4 FROM unnest($1::bytea[], $2::int[]) AS s (txid, vout) \
             WHERE c.txid = s.txid AND c.vout = s.vout",
        )
        .bind(txids)
        .bind(vouts)
        .bind(number)
        .bind(t.txid.as_slice())
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM blocks WHERE height < $1")
        .bind(number - REMEMBERED)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The block at `height` left the chain.
async fn undo(app: &App, height: u64) -> anyhow::Result<()> {
    let number = i64::try_from(height)?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE coins SET spent_height = NULL, spent_by = NULL WHERE spent_height = $1")
        .bind(number)
        .execute(&mut *tx)
        .await?;
    let gone: Vec<(Vec<u8>, i32)> =
        sqlx::query_as("DELETE FROM coins WHERE height = $1 RETURNING txid, vout")
            .bind(number)
            .fetch_all(&mut *tx)
            .await?;
    for (txid, vout) in gone {
        deposits::dropped(&mut tx, &txid, vout).await?;
    }
    sqlx::query("DELETE FROM blocks WHERE height = $1")
        .bind(number)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::warn!(height, "a block left the best chain");
    Ok(())
}
