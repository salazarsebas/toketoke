//! Sign, store, send. A second transaction is built only when the first one is provably over.

use crate::App;
use crate::chain::{Call, Fate, Prepared};

/// A purpose that just failed waits this long before it is tried again.
const COOL_OFF_SECONDS: i32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submitted {
    Applied([u8; 32]),
    /// Sent, or the relayer account is busy. Look again on the next pass.
    Pending,
    /// The chain says there is nothing to do.
    Nothing,
}

#[derive(sqlx::FromRow)]
struct Row {
    tx_hash: Vec<u8>,
    purpose: String,
    envelope: Vec<u8>,
    built_at: i64,
    valid_until: i64,
}

pub async fn call(app: &App, purpose: &str, call: &Call) -> anyhow::Result<Submitted> {
    let account = app.chains.relayer();
    let open: Option<Row> = sqlx::query_as(
        "SELECT tx_hash, purpose, envelope, built_at, valid_until FROM chain_txs WHERE account = $1 AND state = 'open'",
    )
    .bind(&account)
    .fetch_optional(&app.db)
    .await?;
    if let Some(row) = open {
        let prepared = Prepared {
            hash: crate::model::bytes32(&row.tx_hash),
            envelope: row.envelope,
            built_at: u64::try_from(row.built_at)?,
            valid_until: u64::try_from(row.valid_until)?,
        };
        let done = settle(app, &prepared).await?;
        return Ok(match done {
            Fate::Applied if row.purpose == purpose => Submitted::Applied(prepared.hash),
            _ => Submitted::Pending,
        });
    }
    let failed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM chain_txs WHERE purpose = $1 AND state IN ('failed','dead') \
         AND created_at > now() - $2 * interval '1 second')",
    )
    .bind(purpose)
    .bind(COOL_OFF_SECONDS)
    .fetch_one(&app.db)
    .await?;
    if failed {
        return Ok(Submitted::Pending);
    }
    let started = std::time::Instant::now();
    let Some(prepared) = app.chains.prepare(call).await? else {
        return Ok(Submitted::Nothing);
    };
    // Stored before it is sent. Another worker that got here first wins, and these bytes are never sent.
    let stored = sqlx::query(
        "INSERT INTO chain_txs (tx_hash, account, purpose, envelope, built_at, valid_until, signers) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
    )
    .bind(prepared.hash.as_slice())
    .bind(&account)
    .bind(purpose)
    .bind(&prepared.envelope)
    .bind(i64::try_from(prepared.built_at)?)
    .bind(i64::try_from(prepared.valid_until)?)
    .bind(signers(call))
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(Submitted::Pending);
    }
    let prepared_ms = started.elapsed().as_millis();
    tracing::info!(purpose, tx = %hex::encode(prepared.hash), prepared_ms, "sending");
    let fate = settle(app, &prepared).await?;
    tracing::info!(
        purpose,
        ?fate,
        total_ms = started.elapsed().as_millis(),
        "sent"
    );
    Ok(match fate {
        Fate::Applied => Submitted::Applied(prepared.hash),
        _ => Submitted::Pending,
    })
}

fn signers(call: &Call) -> Option<Vec<Vec<u8>>> {
    match call {
        Call::Credit { signatures, .. } => {
            Some(signatures.iter().map(|(key, _)| key.clone()).collect())
        }
        _ => None,
    }
}

async fn settle(app: &App, tx: &Prepared) -> anyhow::Result<Fate> {
    let fate = app.chains.send(tx).await?;
    let state = match fate {
        Fate::Applied => "applied",
        Fate::Failed => "failed",
        Fate::Dead => "dead",
        Fate::Open => return Ok(fate),
    };
    sqlx::query("UPDATE chain_txs SET state = $2 WHERE tx_hash = $1 AND state = 'open'")
        .bind(tx.hash.as_slice())
        .bind(state)
        .execute(&app.db)
        .await?;
    Ok(fate)
}

/// The transaction that carried out `purpose`, if one of ours did.
pub async fn applied(app: &App, purpose: &str) -> sqlx::Result<Option<Vec<u8>>> {
    sqlx::query_scalar(
        "SELECT tx_hash FROM chain_txs WHERE purpose = $1 AND state = 'applied' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(purpose)
    .fetch_optional(&app.db)
    .await
}
