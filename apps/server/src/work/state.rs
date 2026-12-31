//! Every change of a transfer goes through here: the row and its history move together.

use sqlx::postgres::PgConnection;
use uuid::Uuid;

/// What becomes true. Fields left at None keep their value.
#[derive(Default)]
pub struct Change<'a> {
    pub status: &'a str,
    pub step: Option<&'a str>,
    pub reason: Option<&'a str>,
    pub detail: &'a str,
    pub sent: Option<i64>,
    pub fee: Option<i64>,
    pub received: Option<i64>,
    pub external_address: Option<&'a str>,
    pub source: Option<(Vec<u8>, i32)>,
    pub source_height: Option<i64>,
    pub dest_tx: Option<Vec<u8>>,
    pub dest_height: Option<i64>,
    pub refund_tx: Option<Vec<u8>>,
    pub refund_height: Option<i64>,
    pub message_id: Option<Vec<u8>>,
}

/// Nothing changes it any more. An expired transfer is not over: it goes on when something arrives for it after all.
pub fn over(status: &str) -> bool {
    matches!(status, "completed" | "refunded")
}

#[allow(clippy::too_many_lines)]
/// Applies a change if it changes anything. Call inside a transaction.
pub async fn apply(db: &mut PgConnection, id: Uuid, change: Change<'_>) -> sqlx::Result<bool> {
    let old: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT status, reason, step FROM transfers WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?;
    let Some((status, reason, step)) = old else {
        return Ok(false);
    };
    let same = status == change.status
        && reason.as_deref() == change.reason
        && step.as_deref() == change.step;
    if over(&status) || same {
        // Heights move without a new version.
        sqlx::query(
            "UPDATE transfers SET source_height = COALESCE($2, source_height), \
             dest_height = COALESCE($3, dest_height), refund_height = COALESCE($4, refund_height) WHERE id = $1",
        )
        .bind(id)
        .bind(change.source_height)
        .bind(change.dest_height)
        .bind(change.refund_height)
        .execute(db)
        .await?;
        return Ok(false);
    }
    let (source_tx, source_index) = change
        .source
        .map_or((None, None), |(t, i)| (Some(t), Some(i)));
    let version: i32 = sqlx::query_scalar(
        "UPDATE transfers SET status = $2, reason = $3, version = version + 1, updated_at = now(), \
         sent = COALESCE($4, sent), fee = COALESCE($5, fee), received = COALESCE($6, received), \
         external_address = COALESCE($7, external_address), source_tx = COALESCE($8, source_tx), \
         source_index = COALESCE($9, source_index), source_height = COALESCE($10, source_height), \
         dest_tx = COALESCE($11, dest_tx), dest_height = COALESCE($12, dest_height), \
         refund_tx = COALESCE($13, refund_tx), refund_height = COALESCE($14, refund_height), \
         message_id = COALESCE($15, message_id), step = $16 WHERE id = $1 RETURNING version",
    )
    .bind(id)
    .bind(change.status)
    .bind(change.reason)
    .bind(change.sent)
    .bind(change.fee)
    .bind(change.received)
    .bind(change.external_address)
    .bind(source_tx)
    .bind(source_index)
    .bind(change.source_height)
    .bind(change.dest_tx.as_deref())
    .bind(change.dest_height)
    .bind(change.refund_tx.as_deref())
    .bind(change.refund_height)
    .bind(change.message_id)
    .bind(change.step)
    .fetch_one(&mut *db)
    .await?;
    let tx = change
        .dest_tx
        .map(|t| ("destination", t))
        .or(change.refund_tx.map(|t| ("source", t)));
    record(
        db,
        id,
        version,
        change.status,
        change.step,
        change.reason,
        change.detail,
        tx,
    )
    .await?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
/// Appends to the history. `tx` says on which side of the transfer a transaction happened.
pub async fn record(
    db: &mut PgConnection,
    id: Uuid,
    version: i32,
    status: &str,
    step: Option<&str>,
    reason: Option<&str>,
    detail: &str,
    tx: Option<(&str, Vec<u8>)>,
) -> sqlx::Result<()> {
    let (side, hash) = tx.map_or((None, None), |(s, h)| (Some(s), Some(h)));
    sqlx::query(
        "INSERT INTO transfer_events (transfer_id, seq, status, reason, detail, tx_chain, tx_hash, step) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(version)
    .bind(status)
    .bind(reason)
    .bind(detail)
    .bind(side)
    .bind(hash)
    .bind(step)
    .execute(db)
    .await?;
    Ok(())
}
