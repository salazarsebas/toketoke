//! Which burns guardians are asked to sign for, and where they hand it in. Every signature is checked before it is
//! stored.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use toketoke_chains::scval;

use super::{JOB, Snapshot};
use crate::App;
use crate::api::network;
use crate::api::problem::Problem;
use crate::relay::{RENEW_SECONDS, bytes, expiry, now, refused, wrong_signature};
use crate::routes::relay::{OFFERED, whose};
use crate::work::queue;

/// Empty when this server does not serve the route. What is stopped or refused is not offered: signatures end, and a day
/// of a guardian's limit would go to what cannot be paid.
pub async fn work(app: &App) -> Result<Vec<Value>, Problem> {
    let Some(d) = app.chains.thruput() else {
        return Ok(Vec::new());
    };
    // Nothing is stored before the first reading either.
    let Ok(read) = network::last::<Snapshot>(app, JOB).await else {
        return Ok(Vec::new());
    };
    let (operators, cosigners) = (read.value.operators, read.value.cosigners);
    if read.value.escrow.releases_until > u64::try_from(now()).unwrap_or(0) {
        return Ok(Vec::new());
    }
    let escrow = &d.contracts.escrow;
    let open: Vec<i64> = sqlx::query_scalar(
        "WITH next AS (SELECT b.number FROM thruput_burns b WHERE b.escrow = $1 AND NOT b.released \
         AND (b.wait_until IS NULL OR b.wait_until < now()) AND NOT ( \
         EXISTS (SELECT 1 FROM thruput_attestations s WHERE s.escrow = b.escrow AND s.number = b.number \
         AND NOT s.cosigner AND s.guardian_set = $2 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $3) \
         AND EXISTS (SELECT 1 FROM thruput_attestations s WHERE s.escrow = b.escrow AND s.number = b.number \
         AND s.cosigner AND s.guardian_set = $4 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $5)) \
         ORDER BY b.offered_at NULLS FIRST, b.number LIMIT $7) \
         UPDATE thruput_burns r SET offered_at = clock_timestamp() FROM next \
         WHERE r.escrow = $1 AND r.number = next.number RETURNING next.number",
    )
    .bind(escrow)
    .bind(i64::from(operators.set))
    .bind(i64::from(operators.threshold))
    .bind(i64::from(cosigners.set))
    .bind(i64::from(cosigners.threshold))
    .bind(now() + RENEW_SECONDS)
    .bind(OFFERED)
    .fetch_all(&app.db)
    .await?;
    let named = |number| json!({ "escrow": escrow, "number": number });
    Ok(open.into_iter().map(named).collect())
}

#[derive(Deserialize)]
pub struct Attestation {
    escrow: String,
    number: u64,
    guardian_set: u32,
    expiry: u64,
    key: String,
    signature: String,
}

pub async fn attestation(
    State(app): State<App>,
    body: Result<Json<Attestation>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(a) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let d = app.chains.thruput();
    let d = d.filter(|d| d.contracts.escrow == a.escrow);
    let d = d.ok_or_else(|| refused("No such escrow."))?;
    let (key, signature) = (bytes(&a.key)?, bytes(&a.signature)?);
    let expiry = expiry(a.expiry)?;
    let none = || refused("No burn is waiting for this.");
    let number = i64::try_from(a.number).map_err(|_| none())?;
    let open: Option<(String, i64)> = sqlx::query_as(
        "SELECT recipient, units FROM thruput_burns WHERE escrow = $1 AND number = $2 AND NOT released",
    )
    .bind(&a.escrow)
    .bind(number)
    .fetch_optional(&app.db)
    .await?;
    let (named, amount) = open.ok_or_else(none)?;
    let recipient = scval::parse_address(&named).map_err(Problem::internal)?;
    let units = u64::try_from(amount).map_err(Problem::internal)?;
    let route = d
        .route(app.chains.stellar_network())
        .map_err(Problem::internal)?;
    let digest = |registry| {
        let set = a.guardian_set;
        let signed = route.release(a.number, units, &recipient, registry, set, a.expiry);
        signed.map(|t| t.digest()).map_err(Problem::internal)
    };
    let registries = [&*d.contracts.operators, &*d.contracts.cosigners];
    let cosigner = whose(&app, registries, a.guardian_set, digest, &key, &signature).await?;
    let cosigner =
        cosigner.ok_or_else(|| wrong_signature("Not a guardian's attestation of this burn."))?;
    // Only if the burn is still what was signed: the worker may have read it again meanwhile.
    let stored = sqlx::query(
        "INSERT INTO thruput_attestations (escrow, number, cosigner, guardian_set, expiry, key, signature) \
         SELECT escrow, number, $3, $4, $5, $6, $7 FROM thruput_burns \
         WHERE escrow = $1 AND number = $2 AND recipient = $8 AND units = $9 FOR SHARE \
         ON CONFLICT DO NOTHING",
    )
    .bind(&a.escrow)
    .bind(number)
    .bind(cosigner)
    .bind(i64::from(a.guardian_set))
    .bind(expiry)
    .bind(key)
    .bind(signature)
    .bind(named)
    .bind(amount)
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        wake(&app, &a.escrow, number).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Has the release sent at once when both groups may be complete. Only the pass itself checks if they are.
async fn wake(app: &App, escrow: &str, number: i64) -> Result<(), Problem> {
    let read = network::last::<Snapshot>(app, JOB).await?.value;
    let most: (i64, i64) = sqlx::query_as(
        "SELECT coalesce(max(n) FILTER (WHERE NOT cosigner), 0), coalesce(max(n) FILTER (WHERE cosigner), 0) \
         FROM (SELECT cosigner, count(*) AS n FROM thruput_attestations WHERE escrow = $1 AND number = $2 \
         GROUP BY cosigner, guardian_set, expiry) fitting",
    )
    .bind(escrow)
    .bind(number)
    .fetch_one(&app.db)
    .await?;
    let (operators, cosigners) = (read.operators.threshold, read.cosigners.threshold);
    if most.0 >= operators.into() && most.1 >= cosigners.into() {
        queue::wake(&app.db, &[JOB.into()]).await?;
    }
    Ok(())
}
