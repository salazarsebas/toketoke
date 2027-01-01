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
use toketoke_attestation::{Word, ed25519_message};
use toketoke_chains::scval;
use toketoke_chains::vault::{Deposit, Groups, Release, Signature, signer};

use super::{Keys, Route, Snapshot, find};
use crate::App;
use crate::api::network::{self, Read};
use crate::api::problem::Problem;
use crate::model::bytes32;
use crate::relay::{RENEW_SECONDS, bytes, expiry, now, refused, wrong_signature};
use crate::work::{ROUTE, queue};

/// Rows offered of one kind and route, those never offered first, then the longest ago.
pub(crate) const OFFERED: i64 = 100;
/// A sweep whose signatures end sooner is offered again.
const SWEEP_RENEW_SECONDS: i64 = 900;
/// Guardians sign orders to a vault until the third half hour from now, so none ends later than this. With the halves
/// of an hour it keeps one guardian from storing more than a few signatures of one thing.
const ORDER_SECONDS: i64 = 1_800;
const ORDER_MOST_SECONDS: i64 = 3 * ORDER_SECONDS + 600;

/// What of each route waits for guardians: coins to sweep, deposits to attest and withdrawals to sign.
#[derive(Default)]
pub struct Work {
    pub sweeps: Vec<Value>,
    pub credits: Vec<Value>,
    pub releases: Vec<Value>,
}

pub async fn work(app: &App) -> Result<Work, Problem> {
    let mut work = Work::default();
    for route in app.chains.routes() {
        // A route that was never read has nothing stored either.
        let Ok(read) = network::last::<Snapshot>(app, &format!("route:{}", route.asset())).await
        else {
            continue;
        };
        if let Some(keys) = &read.value.keys {
            work.sweeps.extend(sweeps_of(app, route, keys).await?);
            work.releases.extend(releases_of(app, route, keys).await?);
        }
        work.credits.extend(credits_of(app, route, read).await?);
    }
    Ok(work)
}

/// A memo is a decimal string, which readers of JSON do not round.
fn terms(to: &str, salt: i64, memo: Option<String>, refund: &[u8]) -> Value {
    json!({ "to": to, "salt": salt, "memo": memo, "refund": hex::encode(refund) })
}

fn list(group: &[[u8; 20]]) -> Vec<Vec<u8>> {
    group.iter().map(|m| m.to_vec()).collect()
}

fn groups(keys: &Keys) -> Result<Groups, Problem> {
    keys.groups()
        .ok_or_else(|| Problem::internal("the stored groups cannot be read"))
}

/// Commit, recipient, salt, memo and refund of an address.
type Unswept = (Vec<u8>, String, i64, Option<String>, Vec<u8>);
/// Commit, units, transaction, recipient and memo of a deposit.
type Waiting = (Vec<u8>, i64, String, String, Option<String>);

async fn sweeps_of(app: &App, route: &Route, keys: &Keys) -> Result<Vec<Value>, Problem> {
    let g = groups(keys)?;
    let open: Vec<Unswept> = sqlx::query_as(
        "WITH next AS (SELECT a.commit FROM route_addresses a WHERE a.asset = $1 AND a.refund IS NOT NULL \
         AND a.waiting >= $2 AND a.held IS NULL AND NOT EXISTS (SELECT 1 FROM route_sweeps s \
         WHERE s.asset = a.asset AND s.commit = a.commit AND s.guardian_set = $3 AND s.expiry > $4 \
         GROUP BY s.expiry HAVING count(*) FILTER (WHERE s.guardian = ANY($5)) >= $6 \
         AND count(*) FILTER (WHERE s.guardian = ANY($7)) >= $8) \
         ORDER BY a.offered_at NULLS FIRST, a.created_at LIMIT $9) \
         UPDATE route_addresses r SET offered_at = clock_timestamp() FROM next \
         WHERE r.asset = $1 AND r.commit = next.commit \
         RETURNING r.commit, r.recipient, r.salt, r.memo, r.refund",
    )
    .bind(route.asset())
    .bind(i64::try_from(route.deployment.rules.minimum).map_err(Problem::internal)?)
    .bind(i64::from(keys.set))
    .bind(now() + SWEEP_RENEW_SECONDS)
    .bind(list(&g.operators.names))
    .bind(i64::from(g.operators.quorum))
    .bind(list(&g.cosigners.names))
    .bind(i64::from(g.cosigners.quorum))
    .bind(OFFERED)
    .fetch_all(&app.db)
    .await?;
    Ok(open
        .into_iter()
        .map(|(commit, to, salt, memo, refund)| {
            json!({ "asset": route.asset(), "gateway": route.deployment.contracts.gateway,
                    "commit": hex::encode(commit), "terms": terms(&to, salt, memo, &refund) })
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct Uncredited {
    id: Vec<u8>,
    tx: String,
    recipient: String,
    salt: i64,
    memo: Option<String>,
    refund: Vec<u8>,
}

async fn credits_of(app: &App, route: &Route, read: Read<Snapshot>) -> Result<Vec<Value>, Problem> {
    let s = read.value;
    let open: Vec<Uncredited> = sqlx::query_as(
        "WITH next AS (SELECT d.id, d.tx, a.recipient, a.salt, a.memo, a.refund FROM route_deposits d \
         JOIN route_addresses a ON a.asset = d.asset AND a.commit = d.commit \
         JOIN transfers t ON t.id = d.transfer_id \
         WHERE d.asset = $1 AND d.state = 'open' AND t.status = 'authorizing' AND NOT ( \
         EXISTS (SELECT 1 FROM route_attestations s WHERE s.asset = d.asset AND s.id = d.id AND NOT s.cosigner \
         AND s.guardian_set = $2 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $3) \
         AND EXISTS (SELECT 1 FROM route_attestations s WHERE s.asset = d.asset AND s.id = d.id AND s.cosigner \
         AND s.guardian_set = $4 AND s.expiry > $6 GROUP BY s.expiry HAVING count(*) >= $5)) \
         ORDER BY d.offered_at NULLS FIRST, d.first_seen LIMIT $7) \
         UPDATE route_deposits r SET offered_at = clock_timestamp() FROM next \
         WHERE r.asset = $1 AND r.id = next.id \
         RETURNING next.id, next.tx, next.recipient, next.salt, next.memo, next.refund",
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
        .map(|d| {
            json!({ "asset": route.asset(), "gateway": route.deployment.contracts.gateway,
                    "id": hex::encode(d.id), "tx": d.tx,
                    "terms": terms(&d.recipient, d.salt, d.memo, &d.refund) })
        })
        .collect())
}

/// A release that was signed for an earlier set is offered again.
async fn releases_of(app: &App, route: &Route, keys: &Keys) -> Result<Vec<Value>, Problem> {
    let g = groups(keys)?;
    let open: Vec<Vec<u8>> = sqlx::query_scalar(
        "WITH next AS (SELECT w.id FROM route_withdrawals w WHERE w.asset = $1 AND w.state = 'open' AND NOT ( \
         (SELECT count(*) FROM route_signatures s WHERE s.asset = w.asset AND s.id = w.id AND s.guardian_set = $7 \
         AND s.guardian = ANY($2)) >= $3 \
         AND (SELECT count(*) FROM route_signatures s WHERE s.asset = w.asset AND s.id = w.id AND s.guardian_set = $7 \
         AND s.guardian = ANY($4)) >= $5) \
         ORDER BY w.offered_at NULLS FIRST, w.first_seen LIMIT $6) \
         UPDATE route_withdrawals r SET offered_at = clock_timestamp() FROM next \
         WHERE r.asset = $1 AND r.id = next.id RETURNING next.id",
    )
    .bind(route.asset())
    .bind(list(&g.operators.names))
    .bind(i64::from(g.operators.quorum))
    .bind(list(&g.cosigners.names))
    .bind(i64::from(g.cosigners.quorum))
    .bind(OFFERED)
    .bind(i64::from(keys.set))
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

/// The keys of the vault as last read. A signature is only kept for the set that the vault has.
async fn vault_keys(app: &App, route: &Route, set: u32) -> Result<(Keys, Groups), Problem> {
    let read = network::last::<Snapshot>(app, &format!("route:{}", route.asset())).await?;
    let keys = read.value.keys.ok_or_else(Problem::unknown_chain_state)?;
    if keys.set != set {
        return Err(refused("The vault has another set of guardians."));
    }
    let groups = groups(&keys)?;
    Ok((keys, groups))
}

/// Which group's guardian `guardian` is, if `signature` is theirs over `digest`.
fn vouches(
    groups: &Groups,
    digest: &Word,
    guardian: &[u8],
    signature: &Signature,
) -> Result<bool, Problem> {
    let member = |group: &[[u8; 20]]| group.iter().any(|m| m.as_slice() == guardian);
    let cosigner = member(&groups.cosigners.names);
    if !(cosigner || member(&groups.operators.names))
        || signer(digest, signature).is_none_or(|who| who.as_slice() != guardian)
    {
        return Err(wrong_signature(
            "Not the signature of a vault's guardian over this.",
        ));
    }
    Ok(cosigner)
}

/// When an order to a vault ends, if it may end then.
fn order_expiry(seconds: u64) -> Result<i64, Problem> {
    let expiry = i64::try_from(seconds).map_err(|_| refused("The expiry is too far."))?;
    if expiry <= now() || expiry > now() + ORDER_MOST_SECONDS {
        return Err(refused("The expiry is past or too far away."));
    }
    if expiry % ORDER_SECONDS != 0 {
        return Err(refused("The expiry is no full half hour."));
    }
    Ok(expiry)
}

fn signature_of(text: &str) -> Result<Signature, Problem> {
    Signature::try_from(bytes(text)?.as_slice())
        .map_err(|_| Problem::invalid("A signature is 65 bytes."))
}

#[derive(Deserialize)]
pub struct SweepSignature {
    asset: String,
    commit: String,
    guardian_set: u32,
    expiry: u64,
    guardian: String,
    signature: String,
}

pub async fn sweep(
    State(app): State<App>,
    body: Result<Json<SweepSignature>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(s) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let route = route(&app, &s.asset)?;
    let commit = id(&s.commit)?;
    let guardian = bytes(&s.guardian)?;
    let signature = signature_of(&s.signature)?;
    let expiry = order_expiry(s.expiry)?;
    // Only for coins that are really there, so that nobody fills the table for addresses that were never paid.
    let waits: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM route_addresses WHERE asset = $1 AND commit = $2 AND waiting >= $3)",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(i64::try_from(route.deployment.rules.minimum).map_err(Problem::internal)?)
    .fetch_one(&app.db)
    .await?;
    if !waits {
        return Err(refused("No coins wait at this address."));
    }
    let (keys, groups) = vault_keys(&app, route, s.guardian_set).await?;
    let digest = route
        .courier
        .route()
        .sweep(commit, keys.set, s.expiry)
        .digest();
    let cosigner = vouches(&groups, &digest, &guardian, &signature)?;
    let stored = sqlx::query(
        "INSERT INTO route_sweeps (asset, commit, guardian_set, expiry, guardian, signature) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(commit.as_slice())
    .bind(i64::from(keys.set))
    .bind(expiry)
    .bind(&guardian)
    .bind(signature.as_slice())
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        let signed: (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE guardian = ANY($5)), count(*) FILTER (WHERE guardian = ANY($6)) \
             FROM route_sweeps WHERE asset = $1 AND commit = $2 AND guardian_set = $3 AND expiry = $4",
        )
        .bind(route.asset())
        .bind(commit.as_slice())
        .bind(i64::from(keys.set))
        .bind(expiry)
        .bind(list(&groups.operators.names))
        .bind(list(&groups.cosigners.names))
        .fetch_one(&app.db)
        .await?;
        wake_order(&app, route, &groups, cosigner, signed).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Life {
    gateway: String,
    guardian_set: u32,
    expiry: u64,
    guardian: String,
    signature: String,
}

/// A signature of the proposal that names the vault's current groups again.
pub async fn life(
    State(app): State<App>,
    body: Result<Json<Life>, JsonRejection>,
) -> Result<StatusCode, Problem> {
    let Json(l) = body.map_err(|e| Problem::invalid(e.body_text()))?;
    let route = app
        .chains
        .routes()
        .iter()
        .find(|r| r.deployment.contracts.gateway == l.gateway)
        .ok_or_else(|| refused("No such route."))?;
    let guardian = bytes(&l.guardian)?;
    let signature = signature_of(&l.signature)?;
    let expiry = order_expiry(l.expiry)?;
    let (keys, groups) = vault_keys(&app, route, l.guardian_set).await?;
    let hash = groups
        .hash()
        .ok_or_else(|| Problem::internal("groups that no vault takes"))?;
    let digest = route
        .courier
        .route()
        .propose(hash, keys.set, l.expiry)
        .digest();
    let cosigner = vouches(&groups, &digest, &guardian, &signature)?;
    let stored = sqlx::query(
        "INSERT INTO route_lives (asset, guardian_set, expiry, guardian, signature) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(i64::from(keys.set))
    .bind(expiry)
    .bind(&guardian)
    .bind(signature.as_slice())
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        let signed: (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE guardian = ANY($4)), count(*) FILTER (WHERE guardian = ANY($5)) \
             FROM route_lives WHERE asset = $1 AND guardian_set = $2 AND expiry = $3",
        )
        .bind(route.asset())
        .bind(i64::from(keys.set))
        .bind(expiry)
        .bind(list(&groups.operators.names))
        .bind(list(&groups.cosigners.names))
        .fetch_one(&app.db)
        .await?;
        wake_order(&app, route, &groups, cosigner, signed).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `signed` counts the operators and co-signers who signed the same.
async fn wake_order(
    app: &App,
    route: &Route,
    groups: &Groups,
    cosigner: bool,
    signed: (i64, i64),
) -> Result<(), Problem> {
    let (own, other) = match cosigner {
        true => (signed.1, signed.0),
        false => signed,
    };
    let quorums = (
        groups.operators.quorum.into(),
        groups.cosigners.quorum.into(),
    );
    wake(app, route, quorums, cosigner, own, other).await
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
    let open: Option<Waiting> = sqlx::query_as(
        "SELECT d.commit, d.units, d.tx, a.recipient, a.memo FROM route_deposits d \
         JOIN route_addresses a ON a.asset = d.asset AND a.commit = d.commit \
         WHERE d.asset = $1 AND d.id = $2 AND d.state = 'open'",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .fetch_optional(&app.db)
    .await?;
    let (commit, units, tx, to, memo) =
        open.ok_or_else(|| refused("No deposit is waiting for this."))?;
    let memo = memo
        .map(|m| m.parse::<u64>())
        .transpose()
        .map_err(Problem::internal)?;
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
    let digest = |registry| {
        let (to, set) = (recipient.clone(), a.guardian_set);
        let credit = route.courier.route();
        let credit = credit.credit(&deposit, to, memo, registry, set, a.expiry);
        Ok(credit.digest())
    };
    let c = &route.deployment.contracts;
    let registries = [&*c.operators, &*c.cosigners];
    let cosigner = whose(&app, registries, a.guardian_set, digest, &key, &signature).await?;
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
        // Attestations are counted for the registries on Stellar, not for the vault's groups.
        let read = network::last::<Snapshot>(&app, &format!("route:{}", route.asset())).await?;
        let quorums = (
            read.value.operators.threshold.into(),
            read.value.cosigners.threshold.into(),
        );
        wake(&app, route, quorums, cosigner, own, other).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Has the route go on at once when it has all signatures that it waits for. `own` counts those of the group whose
/// guardian has just signed, `other` those of the other group. Each that comes later wakes it once more, because two
/// that come in at the same moment both count the other. Only the pass itself checks if they are enough.
async fn wake(
    app: &App,
    route: &Route,
    (operators, cosigners): (i64, i64),
    cosigner: bool,
    own: i64,
    other: i64,
) -> Result<(), Problem> {
    let enough = match cosigner {
        true => own >= cosigners && other >= operators,
        false => own >= operators && other >= cosigners,
    };
    if enough {
        queue::wake(&app.db, &[format!("{ROUTE}{}", route.asset())]).await?;
    }
    Ok(())
}

/// Which group's guardian signed, if `signature` is the attestation of one over `digest`, which is given the registry:
/// the operators' or the co-signers'. Each group signs for its own.
pub(crate) async fn whose(
    app: &App,
    registries: [&str; 2],
    guardian_set: u32,
    digest: impl Fn(Word) -> Result<Word, Problem>,
    key: &[u8],
    signature: &[u8],
) -> Result<Option<bool>, Problem> {
    for (cosigner, registry) in [false, true].into_iter().zip(registries) {
        let set = app.chains.guardian_set(registry, guardian_set).await?;
        let member = (0u32..)
            .zip(&set.keys)
            .find(|(i, k)| k.as_slice() == key && set.revoked & (1 << i) == 0);
        let Some((_, member)) = member else {
            continue;
        };
        let registry = stellar_strkey::Contract::from_string(registry)
            .map_err(|_| Problem::internal("a registry is not a contract address"))?;
        let digest = digest(registry.0)?;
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
    guardian_set: u32,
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
    let signature = signature_of(&s.signature)?;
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
    let (keys, groups) = vault_keys(&app, route, s.guardian_set).await?;
    let digest = route.courier.route().release(&release, keys.set).digest();
    let cosigner = vouches(&groups, &digest, &guardian, &signature)?;
    let stored = sqlx::query(
        "INSERT INTO route_signatures (asset, id, guardian, signature, guardian_set) VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT DO NOTHING",
    )
    .bind(route.asset())
    .bind(id.as_slice())
    .bind(&guardian)
    .bind(signature.as_slice())
    .bind(i64::from(keys.set))
    .execute(&app.db)
    .await?;
    if stored.rows_affected() == 1 {
        let signed: (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE guardian = ANY($3)), count(*) FILTER (WHERE guardian = ANY($4)) \
             FROM route_signatures WHERE asset = $1 AND id = $2 AND guardian_set = $5",
        )
        .bind(route.asset())
        .bind(id.as_slice())
        .bind(list(&groups.operators.names))
        .bind(list(&groups.cosigners.names))
        .bind(i64::from(keys.set))
        .fetch_one(&app.db)
        .await?;
        wake_order(&app, route, &groups, cosigner, signed).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}
