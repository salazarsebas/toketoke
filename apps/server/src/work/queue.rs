//! The queue: claim, finish, retry. A claim pushes `run_at` forward, so the job of a dead worker comes back by
//! itself, and `attempts` keeps a worker that wakes up late from touching it.

use std::time::Duration;

use sqlx::postgres::PgPool;

#[derive(Debug, sqlx::FromRow)]
pub struct Job {
    pub id: i64,
    pub kind: String,
    pub payload: sqlx::types::Json<serde_json::Value>,
    pub attempts: i32,
}

pub async fn claim(db: &PgPool, lease: Duration) -> sqlx::Result<Option<Job>> {
    sqlx::query_as(
        "UPDATE jobs SET run_at = now() + $1::float8 * interval '1 second', attempts = attempts + 1, woken = false \
         WHERE id = (SELECT id FROM jobs WHERE run_at <= now() ORDER BY run_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
         RETURNING id, kind, payload, attempts",
    )
    .bind(lease.as_secs_f64())
    .fetch_optional(db)
    .await
}

/// Removes a job that is done. False when this worker no longer owns it.
pub async fn finish(db: &PgPool, job: &Job) -> sqlx::Result<bool> {
    let done = sqlx::query("DELETE FROM jobs WHERE id = $1 AND attempts = $2")
        .bind(job.id)
        .bind(job.attempts)
        .execute(db)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Gives a job back, to run after `delay`, or at once if it was woken while it ran. `error` is None for a job that
/// simply runs again.
pub async fn again(
    db: &PgPool,
    job: &Job,
    delay: Duration,
    error: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE jobs SET last_error = $4, \
         run_at = now() + CASE WHEN woken THEN 0 ELSE $3::float8 END * interval '1 second' \
         WHERE id = $1 AND attempts = $2",
    )
    .bind(job.id)
    .bind(job.attempts)
    .bind(delay.as_secs_f64())
    .bind(error)
    .execute(db)
    .await?;
    Ok(())
}

/// Runs the jobs of these kinds now, instead of after their pause. A job that is running has a lease that ends much
/// later than any pause. It keeps it, and runs again as soon as it is done.
pub async fn wake(db: &PgPool, kinds: &[String]) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE jobs SET woken = true, \
         run_at = CASE WHEN run_at < now() + interval '15 seconds' THEN LEAST(run_at, now()) ELSE run_at END \
         WHERE kind = ANY($1)",
    )
    .bind(kinds)
    .execute(db)
    .await?;
    Ok(())
}
