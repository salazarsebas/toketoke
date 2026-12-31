//! When each guardian key last signed something a chain accepted.

use crate::App;
use crate::chain::Txid;
use crate::model;

async fn keep(app: &App, keys: &[Vec<u8>], chain: &str, tx: &[u8], at: u64) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO last_signed (key, chain, tx, at) SELECT k, $2, $3, $4 FROM unnest($1::bytea[]) AS k \
         ON CONFLICT (key) DO UPDATE SET chain = EXCLUDED.chain, tx = EXCLUDED.tx, at = EXCLUDED.at \
         WHERE last_signed.at < EXCLUDED.at",
    )
    .bind(keys)
    .bind(chain)
    .bind(tx)
    .bind(i64::try_from(at)?)
    .execute(&app.db)
    .await?;
    Ok(())
}

/// Our credits that Stellar accepted.
pub async fn credits(app: &App) -> anyhow::Result<()> {
    let applied: Vec<(Vec<u8>, Vec<Vec<u8>>)> = sqlx::query_as(
        "SELECT tx_hash, signers FROM chain_txs WHERE state = 'applied' AND signers IS NOT NULL ORDER BY created_at DESC LIMIT 20",
    )
    .fetch_all(&app.db)
    .await?;
    for (tx, keys) in applied {
        let Some(at) = app.chains.stellar_time(&model::bytes32(&tx)).await? else {
            continue;
        };
        keep(app, &keys, model::STELLAR, &tx, at).await?;
        sqlx::query("UPDATE chain_txs SET signers = NULL WHERE tx_hash = $1")
            .bind(tx)
            .execute(&app.db)
            .await?;
    }
    Ok(())
}

/// A mined payout.
pub async fn payout(app: &App, order: &Txid) -> anyhow::Result<()> {
    let signed: Vec<(Vec<u8>, Vec<Vec<u8>>)> =
        sqlx::query_as("SELECT key, signatures FROM payout_signatures WHERE order_txid = $1")
            .bind(order.as_slice())
            .fetch_all(&app.db)
            .await?;
    if signed.is_empty() {
        return Ok(());
    }
    if let Some((keys, at)) = app.chains.payout_signers(order, &signed).await? {
        keep(app, &keys, app.config.bitcoin.chain(), order, at).await?;
    }
    Ok(())
}
