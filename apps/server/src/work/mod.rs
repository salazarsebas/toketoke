//! The worker. Every job is one pass that reads the chains and the database, works out what is missing and does
//! it. A pass can be killed anywhere and run again, by this process or another.

pub mod deposits;
pub mod queue;
pub mod scan;
pub mod signed;
pub mod state;
pub mod submit;
pub mod withdrawals;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::{App, routes, thruput, webhooks};

/// Kind and seconds between two runs.
const PERIODIC: [(&str, u64); 8] = [
    ("scan", 5),
    ("snapshot", 10),
    ("watch", 10),
    ("events", 5),
    ("credit", 5),
    ("withdrawals", 10),
    ("payouts", 10),
    ("headers", 5),
];
const RELOCATE: (&str, u64) = ("relocate", 600);
/// Longer than any pass should take. A dead worker's job comes back after it.
const LEASE: Duration = Duration::from_secs(120);
const IDLE: Duration = Duration::from_millis(500);
/// For Bitcoin and Stellar. Each route and Thruput add one, so that a network that does not answer holds up nobody else.
const LOOPS: usize = 3;

/// How often the open transaction on Stellar is looked at, as long as there are answers. A ledger closes every 5
/// seconds.
const LOOK: Duration = Duration::from_secs(1);
const LOOK_AFTER_ERROR: Duration = Duration::from_secs(10);

/// The job of one route, one pass of it.
pub(crate) const ROUTE: &str = "route:";
const ROUTE_SECONDS: u64 = 5;

pub async fn seed(app: &App) -> sqlx::Result<()> {
    let routes = app.chains.routes().iter();
    let kinds = PERIODIC.iter().chain([&RELOCATE]).map(|(k, _)| (*k).into());
    let kinds = kinds.chain(routes.map(|r| format!("{ROUTE}{}", r.asset())));
    let thruput = app.chains.thruput().map(|_| thruput::JOB.into());
    for kind in kinds.chain(thruput) {
        sqlx::query(
            "INSERT INTO jobs (kind, dedup_key) VALUES ($1, $1) ON CONFLICT (dedup_key) DO NOTHING",
        )
        .bind::<String>(kind)
        .execute(&app.db)
        .await?;
    }
    Ok(())
}

/// Runs one due job. False when none is due.
pub async fn step(app: &App) -> sqlx::Result<bool> {
    let Some(job) = queue::claim(&app.db, LEASE).await? else {
        return Ok(false);
    };
    let result = run(app, &job.kind).await;
    let every = PERIODIC
        .iter()
        .chain([&RELOCATE])
        .find(|(k, _)| *k == job.kind);
    let other = if job.kind.starts_with(ROUTE) || job.kind == thruput::JOB {
        ROUTE_SECONDS
    } else {
        60
    };
    let delay = Duration::from_secs(every.map_or(other, |(_, s)| *s));
    let error = result.err().map(|e| format!("{e:#}"));
    if let Some(error) = &error {
        tracing::warn!(job = %job.kind, %error, "job failed");
    }
    queue::again(&app.db, &job, delay, error.as_deref()).await?;
    Ok(true)
}

/// One pass of one kind.
pub async fn run(app: &App, kind: &str) -> anyhow::Result<()> {
    match kind {
        "scan" => scan::scan(app).await,
        "snapshot" => deposits::snapshot(app).await,
        "watch" => deposits::watch(app).await,
        "events" => withdrawals::events(app).await,
        "credit" => deposits::credit(app).await,
        "withdrawals" => withdrawals::approve(app).await,
        "payouts" => withdrawals::payouts(app).await,
        "headers" => submit::call(app, "headers", &crate::chain::Call::Headers)
            .await
            .map(|_| ()),
        "relocate" => deposits::relocate(app).await,
        thruput::JOB => match app.chains.thruput() {
            Some(deployment) => thruput::work::pass(app, deployment).await,
            None => anyhow::bail!("Thruput is not served here"),
        },
        // Not a row in `jobs`, which would be two writes a second for nothing. `serve` calls it.
        "sent" => submit::follow(app).await,
        other => match other
            .strip_prefix(ROUTE)
            .and_then(|asset| routes::find(app.chains.routes(), asset))
        {
            Some(route) => routes::work::pass(app, route).await,
            None => anyhow::bail!("unknown job {other}"),
        },
    }
}

/// Runs until `stop` turns true. A pass that is running is finished first.
pub async fn serve(app: App, stop: watch::Receiver<bool>) {
    let loops: Vec<_> =
        (0..LOOPS + app.chains.routes().len() + usize::from(app.chains.thruput().is_some()))
            .map(|_| {
                let (app, mut stop) = (app.clone(), stop.clone());
                tokio::spawn(async move {
                    while !*stop.borrow() {
                        let worked = step(&app).await.unwrap_or_else(|error| {
                            tracing::error!(%error, "the queue cannot be read");
                            false
                        });
                        if !worked {
                            tokio::select! {
                                () = tokio::time::sleep(IDLE) => {}
                                _ = stop.changed() => {}
                            }
                        }
                    }
                })
            })
            .collect();
    // Apart from the loops, so that a receiver that is slow holds up no job.
    let hooks = match webhooks::Sender::new() {
        Ok(sender) => Some(tokio::spawn(webhooks::serve(
            app.clone(),
            Arc::new(sender),
            stop.clone(),
        ))),
        Err(error) => {
            tracing::error!(%error, "webhooks cannot be sent");
            None
        }
    };
    let sent = tokio::spawn({
        let mut stop = stop.clone();
        async move {
            while !*stop.borrow() {
                let looked = run(&app, "sent").await;
                let pause = looked.map_or_else(
                    |error| {
                        tracing::warn!(job = "sent", error = format!("{error:#}"), "job failed");
                        LOOK_AFTER_ERROR
                    },
                    |()| LOOK,
                );
                tokio::select! {
                    () = tokio::time::sleep(pause) => {}
                    _ = stop.changed() => {}
                }
            }
        }
    });
    for l in loops.into_iter().chain([sent]).chain(hooks) {
        let _ = l.await;
    }
}
