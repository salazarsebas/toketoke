//! One pass: read both chains, keep what is new, and release what the guardians signed. It can be killed anywhere and
//! run again.

use time::OffsetDateTime;
use toketoke_chains::thruput::burn_id;

use super::{Burn, Deployment, Event, JOB, Snapshot};
use crate::App;
use crate::chain::{Attestation, Call, ChainError};
use crate::model;
use crate::routes::work::{MARGIN_SECONDS, complete, cursor, keep_cursor};
use crate::work::submit::{self, Submitted};

/// Rows of one kind in one pass, the longest unvisited first.
const PER_PASS: i64 = 50;
/// A burn whose recipient cannot receive would otherwise be asked about in every pass for ever.
const REFUSED_SECONDS: i32 = 600;

pub async fn pass(app: &App, d: &Deployment) -> anyhow::Result<()> {
    app.chains.thruput_checked().await?;
    // One part that cannot be done must not hide the others.
    let read = snapshot(app, d).await;
    let mut results = vec![events(app, d).await, locks(app, d).await];
    match read {
        Ok(read) => {
            results.push(burns(app, d, read.bridge.burns).await);
            results.push(releases(app, d, &read).await);
        }
        Err(error) => results.push(Err(error)),
    }
    results.into_iter().collect()
}

async fn snapshot(app: &App, d: &Deployment) -> anyhow::Result<Snapshot> {
    // Thruput first: every token that is counted there was locked before.
    let bridge = app.chains.thruput_bridge().await?;
    let snapshot = Snapshot {
        bridge,
        escrow: app.chains.thruput_escrow().await?,
        operators: app.chains.current_set(&d.contracts.operators).await?,
        cosigners: app.chains.current_set(&d.contracts.cosigners).await?,
    };
    sqlx::query(
        "INSERT INTO snapshots (name, value) VALUES ($1, $2) \
         ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, observed_at = now()",
    )
    .bind(JOB)
    .bind(sqlx::types::Json(&snapshot))
    .execute(&app.db)
    .await?;
    Ok(snapshot)
}

fn at(seconds: u64) -> anyhow::Result<OffsetDateTime> {
    Ok(OffsetDateTime::from_unix_timestamp(i64::try_from(
        seconds,
    )?)?)
}

async fn events(app: &App, d: &Deployment) -> anyhow::Result<()> {
    let escrow = &d.contracts.escrow;
    let name = format!("thruput-events:{escrow}");
    let since = cursor(app, &name).await?;
    let (events, next) = app.chains.thruput_events(since.as_deref()).await?;
    for event in events {
        match event {
            Event::Locked { id, tx } => {
                let lock = app.chains.thruput_lock(&id).await?;
                let lock = lock.ok_or_else(|| anyhow::anyhow!("a lock without a record"))?;
                sqlx::query(
                    "INSERT INTO thruput_locks (escrow, id, owner, recipient, units, fee, tx, locked_at) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING",
                )
                .bind(escrow)
                .bind(id.as_slice())
                .bind(lock.owner)
                .bind(lock.recipient.as_slice())
                .bind(i64::try_from(lock.units)?)
                .bind(i64::try_from(lock.fee)?)
                .bind(tx.as_slice())
                .bind(at(lock.at)?)
                .execute(&app.db)
                .await?;
            }
            Event::Released { id, fee, tx } => {
                sqlx::query(
                    "INSERT INTO thruput_releases (escrow, id, tx, fee) VALUES ($1, $2, $3, $4) \
                     ON CONFLICT DO NOTHING",
                )
                .bind(escrow)
                .bind(id.as_slice())
                .bind(tx.as_slice())
                .bind(i64::try_from(fee)?)
                .execute(&app.db)
                .await?;
            }
        }
    }
    keep_cursor(app, &name, &next).await?;
    Ok(())
}

/// Looks which locks have their tokens by now.
async fn locks(app: &App, d: &Deployment) -> anyhow::Result<()> {
    let escrow = &d.contracts.escrow;
    let open: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT id FROM thruput_locks WHERE escrow = $1 AND NOT paid \
         ORDER BY looked_at NULLS FIRST, locked_at LIMIT $2",
    )
    .bind(escrow)
    .bind(PER_PASS)
    .fetch_all(&app.db)
    .await?;
    for id in open {
        let paid = app.chains.thruput_paid(&model::bytes32(&id)).await?;
        sqlx::query(
            "UPDATE thruput_locks SET paid = $3, looked_at = now() WHERE escrow = $1 AND id = $2",
        )
        .bind(escrow)
        .bind(id)
        .bind(paid)
        .execute(&app.db)
        .await?;
    }
    Ok(())
}

/// Keeps the burns that are new. They are numbered, so none can be missed. `release` reads them again.
async fn burns(app: &App, d: &Deployment, count: u64) -> anyhow::Result<()> {
    let escrow = &d.contracts.escrow;
    let known: i64 = sqlx::query_scalar(
        "SELECT coalesce(max(number) + 1, 0) FROM thruput_burns WHERE escrow = $1",
    )
    .bind(escrow)
    .fetch_one(&app.db)
    .await?;
    let most = known.saturating_add(PER_PASS);
    for number in known..i64::try_from(count)?.min(most) {
        // In order, or the next pass would start behind a gap.
        let burn = app.chains.thruput_burned(u64::try_from(number)?).await?;
        let burn = burn.ok_or_else(|| anyhow::anyhow!("no burn {number} of {count}"))?;
        keep(app, escrow, number, &burn).await?;
    }
    Ok(())
}

/// Stores a burn. If it was known and is another one now, the signatures for what it was go away with that, in one step.
async fn keep(app: &App, escrow: &str, number: i64, burn: &Burn) -> anyhow::Result<()> {
    let mut db = app.db.begin().await?;
    let changed = sqlx::query(
        "INSERT INTO thruput_burns AS b (escrow, number, owner, recipient, units, burned_at) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (escrow, number) DO UPDATE \
         SET owner = EXCLUDED.owner, recipient = EXCLUDED.recipient, units = EXCLUDED.units, \
         burned_at = EXCLUDED.burned_at, reason = NULL, offered_at = NULL \
         WHERE NOT b.released AND (b.owner, b.recipient, b.units, b.burned_at) \
         IS DISTINCT FROM (EXCLUDED.owner, EXCLUDED.recipient, EXCLUDED.units, EXCLUDED.burned_at)",
    )
    .bind(escrow)
    .bind(number)
    .bind(burn.owner.as_slice())
    .bind(&burn.recipient)
    .bind(i64::try_from(burn.units)?)
    .bind(at(burn.at)?)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() == 1 {
        sqlx::query("DELETE FROM thruput_attestations WHERE escrow = $1 AND number = $2")
            .bind(escrow)
            .bind(number)
            .execute(&mut *db)
            .await?;
    }
    db.commit().await?;
    Ok(())
}

/// What the escrow lets through in this pass.
struct Gate {
    stopped: bool,
    available: u64,
}

async fn releases(app: &App, d: &Deployment, read: &Snapshot) -> anyhow::Result<()> {
    let escrow = &d.contracts.escrow;
    let open: Vec<i64> = sqlx::query_scalar(
        "SELECT number FROM thruput_burns WHERE escrow = $1 AND NOT released \
         AND (wait_until IS NULL OR wait_until < now()) ORDER BY looked_at NULLS FIRST, number LIMIT $2",
    )
    .bind(escrow)
    .bind(PER_PASS)
    .fetch_all(&app.db)
    .await?;
    let now = u64::try_from(OffsetDateTime::now_utc().unix_timestamp())?;
    let mut gate = Gate {
        stopped: read.escrow.releases_until > now,
        available: read.escrow.available.min(read.escrow.locked),
    };
    let mut failed = None;
    for number in open {
        let done = release(app, d, number, &mut gate).await;
        let refused = |e: &anyhow::Error| {
            matches!(e.downcast_ref::<ChainError>(), Some(ChainError::Refused(_)))
        };
        let (released, reason, pause) = match &done {
            Ok(Step::Released) => (true, None, None),
            Ok(Step::Waits(reason)) => (false, *reason, None),
            Err(e) if refused(e) => (false, Some("refused"), Some(REFUSED_SECONDS)),
            Err(_) => (false, None, None),
        };
        sqlx::query(
            "UPDATE thruput_burns SET looked_at = now(), released = $3, reason = $4, \
             wait_until = now() + $5 * interval '1 second' WHERE escrow = $1 AND number = $2",
        )
        .bind(escrow)
        .bind(number)
        .bind(released)
        .bind(reason)
        .bind(pause)
        .execute(&app.db)
        .await?;
        if let Err(error) = done {
            failed = Some(error.context(format!("burn {number}")));
        }
    }
    failed.map_or(Ok(()), Err)
}

enum Step {
    Released,
    /// Why, if it is not for guardians or the next ledger.
    Waits(Option<&'static str>),
}

async fn release(app: &App, d: &Deployment, number: i64, gate: &mut Gate) -> anyhow::Result<Step> {
    let escrow = &d.contracts.escrow;
    let on_chain = u64::try_from(number)?;
    let id = burn_id(on_chain);
    let purpose = format!("release:{escrow}:{number}");
    // Ours, if it is applied, needs no answer from a server that may not have seen it yet.
    if submit::applied(app, &purpose).await?.is_some() || app.chains.thruput_released(&id).await? {
        return Ok(Step::Released);
    }
    // One wrong answer of a server must not stay. Guardians would sign for what the burn is, and none of it would fit.
    let Some(burn) = app.chains.thruput_burned(on_chain).await? else {
        // It never happened. The next burn there gets this number.
        return Ok(Step::Waits(None));
    };
    keep(app, escrow, number, &burn).await?;
    if gate.stopped {
        return Ok(Step::Waits(Some("stopped")));
    }
    let units = burn.units;
    if gate.available < units {
        return Ok(Step::Waits(Some("limit_reached")));
    }
    let operators = quorum(app, d, number, false).await?;
    let cosigners = quorum(app, d, number, true).await?;
    let (Some(operators), Some(cosigners)) = (operators, cosigners) else {
        return Ok(Step::Waits(None));
    };
    let call = Call::Release {
        escrow: escrow.clone(),
        id,
        to: burn.recipient,
        units,
        operators,
        cosigners,
    };
    let sent = submit::call(app, &purpose, &call).await?;
    gate.available -= units;
    Ok(match sent {
        Submitted::Applied(_) => Step::Released,
        Submitted::Pending | Submitted::Nothing => Step::Waits(None),
    })
}

async fn quorum(
    app: &App,
    d: &Deployment,
    number: i64,
    cosigner: bool,
) -> anyhow::Result<Option<Attestation>> {
    let c = &d.contracts;
    let registry = if cosigner { &c.cosigners } else { &c.operators };
    let rows = sqlx::query_as(
        "SELECT guardian_set, expiry, key, signature FROM thruput_attestations \
         WHERE escrow = $1 AND number = $2 AND cosigner = $3 AND expiry > $4 \
         ORDER BY guardian_set DESC, expiry DESC, key",
    )
    .bind(&c.escrow)
    .bind(number)
    .bind(cosigner)
    .bind(OffsetDateTime::now_utc().unix_timestamp() + MARGIN_SECONDS)
    .fetch_all(&app.db)
    .await?;
    complete(app, registry, rows).await
}
