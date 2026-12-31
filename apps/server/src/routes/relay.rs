//! What guardians of a route are asked to sign, and where they hand it in. Every signature is checked before it is
//! stored.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use ed25519_dalek::{Signature as Ed25519, VerifyingKey};
use serde::Deserialize;
use serde_json::{Value, json};
use stellar_xdr::{Limits, WriteXdr};
use toketoke_attestation::ed25519_message;
use toketoke_chains::scval;
use toketoke_chains::vault::{Deposit, Release, Signature, signer};

use super::{Route, Snapshot, find};
use crate::App;
use crate::api::network::{self, Read};
use crate::api::problem::Problem;
use crate::model::bytes32;
use crate::relay::{RENEW_SECONDS, bytes, expiry, now, refused, wrong_signature};
use crate::work::{ROUTE, queue};

/// Rows offered of one kind and route, those never offered first, then the longest ago.
const OFFERED: i64 = 100;

/// Deposits to attest and withdrawals to sign, of every route that was read.
pub async fn work(app: &App) -> Result<(Vec<Value>, Vec<Value>), Problem> {
    let (mut credits, mut releases) = (Vec::new(), Vec::new());
    for route in app.chains.routes() {
        // A route that was never read has nothing stored either.
        let Ok(read) = network::last::<Snapshot>(app, &format!("route:{}", route.asset())).await
        else {
            continue;
        };
        credits.extend(credits_of(app, route, read).await?);
        releases.extend(releases_of(app, route).await?);
    }
    Ok((credits, releases))
}

async fn credits_of(app: &App, route: &Route, read: Read<Snapshot>) -> Result<Vec<Value>, Problem> {
    let s = read.value;
    let open: Vec<(Vec<u8>, String, String, i64)> = sqlx::query_as(
        "WITH next AS (SELECT d.id, d.tx, a.recipient, a.salt FROM route_deposits d \
         JOIN route_addresses a ON a.asset = d.asset AND a.commit = d.commit \
         JOIN transfers t ON t.id = d.transfer_id \
         WHERE d.asset = $1 AND d.state = 'open' AND t.status = 'authorizing' AND NOT ( \
         EXISTS (SELECT 1 FROM route_attestations s WHERE s.asset = d.asset AND s.id = d.id AND NOT s.cosigner \
         AND s.guardian_set = $2 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $3) \
         AND EXISTS (SELECT 1 FROM route_attestations s WHERE s.asset = d.asset AND s.id = d.id AND s.cosigner \
         AND s.guardian_set = $4 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $5)) \
         ORDER BY d.offered_at NULLS FIRST, d.first_seen LIMIT $7) \
         UPDATE route_deposits r SET offered_at = clock_timestamp() FROM next \
         WHERE r.asset = $1 AND r.id = next.id RETURNING next.id, next.tx, next.recipient, next.salt",
    )
    .bind(route.asset())
    .bind(i64::from(s.operators.set))
    .bind(i64::from(s.operators.threshold))
    .bind(i64::from(s.cosigners.set))
    .bind(i64::from(s.cosigners.threshold))
    .bind(now() + RENEW_SECONDS)
    .bind(OFFERED)
    .fetch_all(&app.db)
    .await?;
    Ok(open
        .into_iter()
        .map(|(id, tx, to, salt)| {
            json!({ "asset": route.asset(), "gateway": route.deployment.contracts.gateway,
                    "id": hex::encode(id), "tx": tx, "to": to, "salt": salt })
        })
        .collect())
}

async fn releases_of(app: &App, route: &Route) -> Result<Vec<Value>, Problem> {
    let g = &route.guardians;
    let list = |group: &[[u8; 20]]| group.iter().map(|m| m.to_vec()).collect::<Vec<_>>();
    let quorum = |n: usize| i64::try_from(n).map_err(Problem::internal);
    let open: Vec<Vec<u8>> = sqlx::query_scalar(
        "WITH next AS (SELECT w.id FROM route_withdrawals w WHERE w.asset = $1 AND w.state = 'open' AND NOT ( \
         (SELECT count(*) FROM route_signatures s WHERE s.asset = w.asset AND s.id = w.id AND s.guardian = ANY($2)) >= $3 \
         AND (SELECT count(*) FROM route_signatures s WHERE s.asset = w.asset AND s.id = w.id AND s.guardian = ANY($4)) >= $5) \
         ORDER BY w.offered_at NULLS FIRST, w.first_seen LIMIT $6) \
         UPDATE route_withdrawals r SET offered_at = clock_timestamp() FROM next \
         WHERE r.asset = $1 AND r.id = next.id RETURNING next.id",
    )
    .bind(route.asset())
    .bind(list(&g.operators))
    .bind(quorum(g.operator_quorum)?)
    .bind(list(&g.cosigners))
    .bind(quorum(g.cosigner_quorum)?)
    .bind(OFFERED)
    .fetch_all(&app.db)
    .await?;
    Ok(open
        .into_iter()
        .map(|id| {
            json!({ "asset": route.asset(), "gateway": route.deployment.contracts.gateway,
                    "id": hex::encode(id) })
        })
        .collect())
}

fn route<'a>(app: &'a App, asset: &str) -> Result<&'a Arc<Route>, Problem> {
    find(app.chains.routes(), asset).ok_or_else(|| refused("No such route."))
}

fn id(text: &str) -> Result<[u8; 32], Problem> {
    bytes(text)?
        .try_into()
        .map_err(|_| Problem::invalid("An id is 32 bytes."))
}

#[derive(Deserialize)]
pub struct Attestation {
    asset: String,
    id: String,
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
    let route = route(&app, &a.asset)?;
    let id = id(&a.id)?;
    let (key, signature) = (bytes(&a.key)?, bytes(&a.signature)?);
    let expiry = expiry(a.expiry)?;
    let open: Option<(Vec<u8>, i64, String, String)> = sqlx::query_as(
        "SELECT d.commit, d.units, d.tx, a.recipient FROM route_deposits d \
         JOIN route_addresses a ON a.asset = d.asset AND a.commit = d.commit \
         WHERE d.asset = $1 AND d.id = $2 AND d.state = 'open'",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .fetch_optional(&app.db)
    .await?;
    let (commit, units, tx, to) = open.ok_or_else(|| refused("No deposit is waiting for this."))?;
    let deposit = Deposit {
        id,
        commit: bytes32(&commit),
        units: u64::try_from(units).map_err(Problem::internal)?,
        tx,
    };
    let recipient = scval::parse_address(&to)
        .map_err(Problem::internal)?
        .to_xdr(Limits::none())
        .map_err(Problem::internal)?;
    let cosigner = whose(&app, route, &deposit, recipient, &a, &key, &signature).await?;
    let cosigner =
        cosigner.ok_or_else(|| wrong_signature("Not a guardian's attestation of this deposit."))?;
    let stored = sqlx::query(
        "INSERT INTO route_attestations (asset, id, cosigner, guardian_set, expiry, key, signature) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .bind(cosigner)
    .bind(i64::from(a.guardian_set))
    .bind(expiry)
    .bind(key)
    .bind(signature)
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        // Only those of one guardian set that end at the same time fit together.
        let (own, other) = sqlx::query_as(
            "SELECT coalesce(max(n) FILTER (WHERE cosigner = $3 AND guardian_set = $4 AND expiry = $5), 0), \
             coalesce(max(n) FILTER (WHERE cosigner <> $3), 0) \
             FROM (SELECT cosigner, guardian_set, expiry, count(*) AS n FROM route_attestations \
             WHERE asset = $1 AND id = $2 GROUP BY cosigner, guardian_set, expiry) fitting",
        )
        .bind(route.asset())
        .bind(id.as_slice())
        .bind(cosigner)
        .bind(i64::from(a.guardian_set))
        .bind(expiry)
        .fetch_one(&app.db)
        .await?;
        wake(&app, route, cosigner, own, other).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Has the route go on at once when it has all signatures that it waits for. `own` counts those of the group whose
/// guardian has just signed, `other` those of the other group. Each that comes later wakes it once more, because two
/// that come in at the same moment both count the other. Only the pass itself checks if they are enough.
async fn wake(
    app: &App,
    route: &Route,
    cosigner: bool,
    own: i64,
    other: i64,
) -> Result<(), Problem> {
    let g = &route.guardians;
    let quorum = |n: usize| i64::try_from(n).map_err(Problem::internal);
    let (operators, cosigners) = (quorum(g.operator_quorum)?, quorum(g.cosigner_quorum)?);
    let enough = match cosigner {
        true => own >= cosigners && other >= operators,
        false => own >= operators && other >= cosigners,
    };
    if enough {
        queue::wake(&app.db, &[format!("{ROUTE}{}", route.asset())]).await?;
    }
    Ok(())
}

/// Which group's guardian signed, if `signature` is the attestation of one for this deposit. Each group signs for
/// its own registry.
async fn whose(
    app: &App,
    route: &Route,
    deposit: &Deposit,
    recipient: Vec<u8>,
    a: &Attestation,
    key: &[u8],
    signature: &[u8],
) -> Result<Option<bool>, Problem> {
    let c = &route.deployment.contracts;
    for (cosigner, registry) in [(false, &c.operators), (true, &c.cosigners)] {
        let set = app.chains.guardian_set(registry, a.guardian_set).await?;
        let member = (0u32..)
            .zip(&set.keys)
            .find(|(i, k)| k.as_slice() == key && set.revoked & (1 << i) == 0);
        let Some((_, member)) = member else {
            continue;
        };
        let registry = stellar_strkey::Contract::from_string(registry)
            .map_err(|_| Problem::internal("a registry is not a contract address"))?;
        let digest = route
            .courier
            .route()
            .credit(deposit, recipient, registry.0, a.guardian_set, a.expiry)
            .digest();
        let signed = VerifyingKey::from_bytes(member).is_ok_and(|key| {
            Ed25519::from_slice(signature)
                .is_ok_and(|s| key.verify_strict(&ed25519_message(&digest), &s).is_ok())
        });
        return Ok(signed.then_some(cosigner));
    }
    Ok(None)
}

#[derive(Deserialize)]
pub struct Signed {
    asset: String,
    id: String,
    guardian: String,
    signature: String,
}

pub async fn signature(
    State(app): State<App>,
    body: Result<Json<Signed>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(s) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let route = route(&app, &s.asset)?;
    let id = id(&s.id)?;
    let guardian = bytes(&s.guardian)?;
    let signature = Signature::try_from(bytes(&s.signature)?.as_slice())
        .map_err(|_| Problem::invalid("A signature is 65 bytes."))?;
    let open: Option<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT recipient, units FROM route_withdrawals WHERE asset = $1 AND id = $2 AND state = 'open'",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .fetch_optional(&app.db)
    .await?;
    let (recipient, units) = open.ok_or_else(|| refused("No withdrawal is waiting for this."))?;
    let release = Release {
        id,
        recipient: bytes32(&recipient),
        units: u64::try_from(units).map_err(Problem::internal)?,
    };
    let digest = route.courier.route().release(&release).digest();
    let g = &route.guardians;
    let member = |group: &[[u8; 20]]| group.iter().any(|m| m.as_slice() == guardian);
    let cosigner = member(&g.cosigners);
    if !(cosigner || member(&g.operators))
        || signer(&digest, &signature).is_none_or(|who| who.as_slice() != guardian)
    {
        return Err(wrong_signature(
            "Not the signature of a vault's guardian over this release.",
        ));
    }
    let stored = sqlx::query(
        "INSERT INTO route_signatures (asset, id, guardian, signature) VALUES ($1, $2, $3, $4) \
         ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .bind(&guardian)
    .bind(signature.as_slice())
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        let signed: (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE guardian = ANY($3)), count(*) FILTER (WHERE guardian = ANY($4)) \
             FROM route_signatures WHERE asset = $1 AND id = $2",
        )
        .bind(route.asset())
        .bind(id.as_slice())
        .bind(g.operators.iter().map(|m| m.to_vec()).collect::<Vec<_>>())
        .bind(g.cosigners.iter().map(|m| m.to_vec()).collect::<Vec<_>>())
        .fetch_one(&app.db)
        .await?;
        let (own, other) = match cosigner {
            true => (signed.1, signed.0),
            false => signed,
        };
        wake(&app, route, cosigner, own, other).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
