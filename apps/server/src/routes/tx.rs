//! Our transactions on a network: stored, sent, looked at again. A new one for the same purpose is built only when
//! the last one is provably over.

use toketoke_chains::vault::{self, Call, Fate, Prepared};

use super::Route;
use crate::App;

/// A purpose whose transaction failed waits this long before it is tried again, twice as long after each further
/// failure and at most a day. A recipient that fails on purpose costs us little that way.
const COOL_OFF_SECONDS: i32 = 60;
const SWEEP: &str = "sweep:";

async fn settle(app: &App, route: &Route, tx: &Prepared) -> anyhow::Result<Fate> {
    let fate = route.courier.send(tx).await?;
    let state = match fate {
        Fate::Applied => "applied",
        Fate::Failed => "failed",
        Fate::Dead => "dead",
        Fate::Open => return Ok(fate),
    };
    sqlx::query("UPDATE route_txs SET state = $3 WHERE asset = $1 AND tx = $2")
        .bind(route.asset())
        .bind(&tx.tx)
        .bind(state)
        .execute(&app.db)
        .await?;
    Ok(fate)
}

/// Follows the transaction that is on its way, if there is one.
pub async fn follow(app: &App, route: &Route) -> anyhow::Result<()> {
    let open: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT tx, envelope FROM route_txs WHERE asset = $1 AND state = 'open'")
            .bind(route.asset())
            .fetch_optional(&app.db)
            .await?;
    if let Some((tx, envelope)) = open {
        settle(app, route, &Prepared { tx, envelope }).await?;
    }
    Ok(())
}

/// Makes `call` happen, for work that is still not done. Returns the transaction that carries it, or `None` if none
/// does yet. An error of the courier that says `Refused` is a call that would fail.
pub async fn carry(
    app: &App,
    route: &Route,
    purpose: &str,
    call: &Call,
) -> anyhow::Result<Option<String>> {
    let latest: Option<(String, Vec<u8>, String, bool)> = sqlx::query_as(
        "SELECT tx, envelope, state, created_at > now() - interval '1 second' * LEAST(86400, $3 * 2 ^ LEAST(10, \
         (SELECT count(*) - 1 FROM route_txs f WHERE f.asset = $1 AND f.purpose = $2 AND f.state = 'failed'))) \
         FROM route_txs WHERE asset = $1 AND purpose = $2 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(route.asset())
    .bind(purpose)
    .bind(COOL_OFF_SECONDS)
    .fetch_optional(&app.db)
    .await?;
    match latest {
        Some((tx, _, state, _)) if state == "open" => return Ok(Some(tx)),
        // In a block, but the work is not final: it can still be undone, and then the same bytes go out again.
        Some((tx, envelope, state, _)) if state == "applied" => {
            let prepared = Prepared { tx, envelope };
            let fate = settle(app, route, &prepared).await?;
            // One that turned out not to count is replaced on the next pass.
            let counts = matches!(fate, Fate::Applied | Fate::Open);
            return Ok(counts.then_some(prepared.tx));
        }
        Some((_, _, state, recent)) if state == "failed" && recent => return Ok(None),
        _ => {}
    }
    let busy: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM route_txs WHERE asset = $1 AND state = 'open')",
    )
    .bind(route.asset())
    .fetch_one(&app.db)
    .await?;
    if busy {
        return Ok(None);
    }
    let prepared = route.courier.prepare(call).await?;
    // Stored before it is sent. Another worker that got here first wins, and these bytes are never sent.
    let stored = sqlx::query(
        "INSERT INTO route_txs (asset, tx, purpose, envelope) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(&prepared.tx)
    .bind(purpose)
    .bind(&prepared.envelope)
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(None);
    }
    tracing::info!(asset = route.asset(), purpose, tx = %prepared.tx, "sending");
    settle(app, route, &prepared).await?;
    Ok(Some(prepared.tx))
}

/// The purpose of a sweep that takes what came after the first `known` deposits of an address.
pub fn sweep_of(commit: &[u8; 32], known: u32) -> String {
    format!("{SWEEP}{}:{known}", hex::encode(commit))
}

pub async fn last_was_a_sweep(app: &App, route: &Route) -> sqlx::Result<bool> {
    let last: Option<String> = sqlx::query_scalar(
        "SELECT purpose FROM route_txs WHERE asset = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(route.asset())
    .fetch_optional(&app.db)
    .await?;
    Ok(last.is_some_and(|purpose| purpose.starts_with(SWEEP)))
}

/// The newest transaction for `purpose` that may have done it.
pub async fn done_by(app: &App, route: &Route, purpose: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT tx FROM route_txs WHERE asset = $1 AND purpose = $2 AND state = 'applied' \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(route.asset())
    .bind(purpose)
    .fetch_optional(&app.db)
    .await
}

/// What the courier refused, if that is why `carry` failed.
pub fn refused(error: &anyhow::Error) -> Option<&str> {
    match error.downcast_ref::<vault::Error>() {
        Some(vault::Error::Refused(why)) => Some(why),
        _ => None,
    }
}
