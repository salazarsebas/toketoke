//! `/v1/thruput`: the contracts, what they let through, and where a lock or a burn is.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde_json::{Value, json};
use time::OffsetDateTime;
use toketoke_chains::thruput::{burn_id, show};

use super::{Deployment, JOB, Snapshot};
use crate::App;
use crate::api::network::{self, Read, time};
use crate::api::problem::Problem;
use crate::model::{STELLAR, STELLAR_DECIMALS, bytes32, explorer, rfc3339};
use crate::routes::FeePlan;
use crate::routes::api::basis_points;

fn units(n: impl ToString) -> Value {
    json!({ "units": n.to_string(), "decimals": STELLAR_DECIMALS })
}

fn missing(detail: &str) -> Problem {
    Problem::new(StatusCode::NOT_FOUND, "not_found", detail)
}

fn served(app: &App) -> Result<&Deployment, Problem> {
    let served = app.chains.thruput();
    served.ok_or_else(|| missing("This server does not serve Thruput."))
}

/// `into` is the way to Thruput. The escrow calls the fee of a lock the one for what leaves it.
/// `ceiling` is the most that the escrow takes.
fn direction(read: &Read<Snapshot>, now: u64, into: bool, ceiling: u64) -> Value {
    let (bridge, escrow) = (&read.value.bridge, &read.value.escrow);
    let stopped = match into {
        true => escrow.locks_stopped,
        false => escrow.releases_until > now,
    };
    let (status, reason) = match (stopped, read.health()) {
        (true, _) => ("stopped", Some("stopped")),
        (_, "down") => ("unavailable", Some("chain_unread")),
        _ => ("open", None),
    };
    let available = match (status, into) {
        // Both contracts have the same ceiling. Here it is less what waits for its proof, or for its release.
        ("open", true) => bridge.available.min(ceiling.saturating_sub(escrow.locked)),
        ("open", false) => escrow.available.min(escrow.locked),
        _ => 0,
    };
    let until = (!into && stopped).then_some(escrow.releases_until);
    json!({
        "status": status,
        "reason": reason,
        "until": until.and_then(time),
        "available": units(available),
        "minimum_fee": units(escrow.fees.at(now, !into)),
        "next_minimum_fee": next(&escrow.fees, now, !into),
    })
}

fn next(plan: &FeePlan, now: u64, released: bool) -> Value {
    let least = plan.announced(now, released);
    least.map_or(
        Value::Null,
        |(least, from)| json!({ "minimum": units(least), "from": time(from) }),
    )
}

pub async fn overview(State(app): State<App>) -> Result<Json<Value>, Problem> {
    let d = served(&app)?;
    let read = network::last::<Snapshot>(&app, JOB).await?;
    let now = u64::try_from(OffsetDateTime::now_utc().unix_timestamp()).unwrap_or(0);
    let ppm: u64 = d.rules.fee_ppm.parse().map_err(Problem::internal)?;
    let ceiling = d.rules.ceiling.parse().map_err(Problem::internal)?;
    let c = &d.contracts;
    Ok(Json(json!({
        "stellar": { "chain": STELLAR, "escrow": c.escrow, "token": c.token,
                     "operators": c.operators, "cosigners": c.cosigners },
        "thruput": { "network": d.network, "bridge": d.bridge_address, "client": d.client_address },
        "limits": {
            "minimum": units(&d.rules.minimum),
            "maximum": units(&d.rules.maximum),
            "burst": units(&d.rules.burst),
            "per_day": units(&d.rules.per_day),
            "ceiling": units(&d.rules.ceiling),
        },
        "fee_basis_points": basis_points(ppm),
        "locked": units(read.value.escrow.locked),
        "supply": units(read.value.bridge.supply),
        "to_thruput": direction(&read, now, true, ceiling),
        "to_stellar": direction(&read, now, false, ceiling),
        "observed_at": rfc3339(read.observed_at),
    })))
}

type LockRow = (String, Vec<u8>, i64, i64, Vec<u8>, OffsetDateTime, bool);

pub async fn lock(
    State(app): State<App>,
    Path(text): Path<String>,
) -> Result<Json<Value>, Problem> {
    let d = served(&app)?;
    let id = hex::decode(&text).ok().filter(|id| id.len() == 32);
    let id = id.ok_or_else(|| Problem::invalid("The id of a lock is 32 bytes in hex."))?;
    let row: Option<LockRow> = sqlx::query_as(
        "SELECT owner, recipient, units, fee, tx, locked_at, paid FROM thruput_locks \
         WHERE escrow = $1 AND id = $2",
    )
    .bind(&d.contracts.escrow)
    .bind(&id)
    .fetch_optional(&app.db)
    .await?;
    let (owner, recipient, received, fee, tx, at, paid) =
        row.ok_or_else(|| missing("No lock with this id was seen."))?;
    Ok(Json(json!({
        "id": hex::encode(&id),
        "status": if paid { "completed" } else { "proving" },
        "sender": owner,
        "recipient": show(&bytes32(&recipient)),
        "sent": units(received.saturating_add(fee)),
        "fee": units(fee),
        "received": units(received),
        "created_at": rfc3339(at),
        "transaction": transaction(&tx),
    })))
}

fn transaction(tx: &[u8]) -> Value {
    json!({ "chain": STELLAR, "hash": hex::encode(tx), "url": explorer(STELLAR, tx) })
}

type BurnRow = (Vec<u8>, String, i64, OffsetDateTime, bool, Option<String>);

pub async fn burn(
    State(app): State<App>,
    Path(text): Path<String>,
) -> Result<Json<Value>, Problem> {
    let d = served(&app)?;
    let number: u64 = text
        .parse()
        .map_err(|_| Problem::invalid("The number of a burn is a whole number."))?;
    let none = || missing("No burn with this number was seen.");
    let row: Option<BurnRow> = sqlx::query_as(
        "SELECT owner, recipient, units, burned_at, released, reason FROM thruput_burns \
         WHERE escrow = $1 AND number = $2",
    )
    .bind(&d.contracts.escrow)
    .bind(i64::try_from(number).map_err(|_| none())?)
    .fetch_optional(&app.db)
    .await?;
    let (owner, recipient, sent, at, released, reason) = row.ok_or_else(none)?;
    let paid: Option<(Vec<u8>, i64)> =
        sqlx::query_as("SELECT tx, fee FROM thruput_releases WHERE escrow = $1 AND id = $2")
            .bind(&d.contracts.escrow)
            .bind(burn_id(number).as_slice())
            .fetch_optional(&app.db)
            .await?;
    let status = match (released, &reason) {
        (true, _) => "completed",
        (false, Some(_)) => "on_hold",
        (false, None) => "authorizing",
    };
    let fee = paid.as_ref().map(|(_, fee)| *fee);
    Ok(Json(json!({
        "number": number,
        "status": status,
        "reason": reason.filter(|_| !released),
        "sender": show(&bytes32(&owner)),
        "recipient": recipient,
        "sent": units(sent),
        "fee": fee.map(units),
        "received": fee.map(|fee| units(sent - fee)),
        "created_at": rfc3339(at),
        "transaction": paid.map(|(tx, _)| transaction(&tx)),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::Least;
    use crate::thruput::Escrow;

    fn read(age: i64, change: impl FnOnce(&mut Escrow)) -> Read<Snapshot> {
        let mut value = Snapshot::default();
        value.bridge.available = 70;
        value.escrow = Escrow {
            locked: 30,
            available: 50,
            ..Escrow::default()
        };
        change(&mut value.escrow);
        Read {
            value,
            observed_at: OffsetDateTime::now_utc() - time::Duration::seconds(age),
        }
    }

    #[test]
    fn what_can_move_is_what_both_contracts_let_through() {
        let open = read(0, |_| {});
        assert_eq!(direction(&open, 9, true, 1_000)["available"], units(70));
        // Nothing beyond what is locked can be released.
        assert_eq!(direction(&open, 9, false, 1_000)["available"], units(30));
        // No more is taken in than can ever exist, though the bridge would have room for 70.
        assert_eq!(direction(&open, 9, true, 90)["available"], units(60));
        assert_eq!(direction(&open, 9, true, 30)["available"], units(0));
        assert_eq!(direction(&open, 9, true, 20)["available"], units(0));
        let limited = read(0, |e| e.available = 20);
        assert_eq!(direction(&limited, 9, false, 1_000)["available"], units(20));
    }

    #[test]
    fn a_stop_closes_one_direction_and_an_old_reading_both() {
        let stopped = read(0, |e| e.releases_until = 10);
        let out = direction(&stopped, 9, false, 1_000);
        assert_eq!(
            (&out["status"], &out["available"]),
            (&json!("stopped"), &units(0))
        );
        assert_eq!(out["until"], "1970-01-01T00:00:10Z");
        assert_eq!(direction(&stopped, 9, true, 1_000)["status"], "open");
        assert_eq!(direction(&stopped, 10, false, 1_000)["status"], "open");
        let locks = read(0, |e| e.locks_stopped = true);
        assert_eq!(direction(&locks, 9, true, 1_000)["status"], "stopped");
        assert_eq!(direction(&locks, 9, false, 1_000)["status"], "open");
        let old = read(601, |_| {});
        for into in [true, false] {
            assert_eq!(direction(&old, 9, into, 1_000)["status"], "unavailable");
        }
    }

    #[test]
    fn a_rise_of_the_fee_is_told_before_it_counts() {
        let plan = read(0, |e| {
            e.fees = FeePlan {
                current: Least {
                    min_in: 1,
                    min_out: 1,
                },
                next: Least {
                    min_in: 1,
                    min_out: 5,
                },
                from: 100,
            };
        });
        // What leaves the escrow's side of Stellar is what goes to Thruput.
        let into = direction(&plan, 99, true, 1_000);
        assert_eq!(into["minimum_fee"], units(1));
        assert_eq!(into["next_minimum_fee"]["minimum"], units(5));
        assert_eq!(direction(&plan, 100, true, 1_000)["minimum_fee"], units(5));
        assert_eq!(
            direction(&plan, 99, false, 1_000)["next_minimum_fee"],
            Value::Null
        );
    }
}
