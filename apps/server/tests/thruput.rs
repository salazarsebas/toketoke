//! XLM on Thruput: locks that are watched, and burns that guardians sign and the worker has paid.

#[allow(dead_code)]
mod common;
#[path = "common/thruput.rs"]
mod crossing;

use common::{ACCOUNT, Test, expiry, start};
use crossing::{XLM, contract, deployment, key, lock, serving};
use ed25519_dalek::Signer;
use serde_json::{Value, json};
use toketoke_attestation::ed25519_message;
use toketoke_chains::scval;
use toketoke_server::chain::Call;
use toketoke_server::thruput::Burn;

fn burn(t: &Test, units: u64, recipient: &str) {
    t.chains.state().thruput.burns.push(Burn {
        owner: [0; 32],
        recipient: recipient.into(),
        units,
        at: 1_700_000_000,
    });
}

/// What the program of a guardian hands in. `group` is 0 for an operator and 1 for a co-signer.
fn attestation(number: u64, units: u64, to: &str, group: usize, n: u8, expiry: i64) -> Value {
    let d = deployment();
    let registry = [&d.contracts.operators, &d.contracts.cosigners][group];
    let registry = stellar_strkey::Contract::from_string(registry).expect("an address");
    let to = scval::parse_address(to).expect("an address");
    let expiry = u64::try_from(expiry).expect("a time");
    let route = d.route([9; 32]).expect("a route");
    let transfer = route.release(number, units, &to, registry.0, 1, expiry);
    let digest = transfer.expect("a message").digest();
    json!({ "escrow": d.contracts.escrow, "number": number, "guardian_set": 1, "expiry": expiry,
            "key": hex::encode(key(n).verifying_key().to_bytes()),
            "signature": hex::encode(key(n).sign(&ed25519_message(&digest)).to_bytes()) })
}

async fn post(t: &Test, body: Value) -> u16 {
    let path = "/relay/v1/burn-attestations";
    let (status, _) = t.request("POST", path, Some(body), None).await;
    status.as_u16()
}

async fn sign(t: &Test, number: u64, units: u64, keys: &[(usize, u8)]) {
    for (group, n) in keys {
        let body = attestation(number, units, ACCOUNT, *group, *n, expiry(2));
        assert_eq!(post(t, body).await, 204);
    }
}

async fn asked(t: &Test) -> Vec<u64> {
    let (status, work) = t.get("/relay/v1/work").await;
    assert_eq!(status, 200, "{work}");
    let burns = work["burns"].as_array().expect("a list");
    let number = |b: &Value| {
        assert_eq!(b["escrow"], contract(1));
        b["number"].as_u64().expect("a number")
    };
    burns.iter().map(number).collect()
}

async fn of(t: &Test, number: u64) -> Value {
    let (status, body) = t.get(&format!("/v1/thruput/burns/{number}")).await;
    assert_eq!(status, 200, "{body}");
    body
}

const ALL: [(usize, u8); 4] = [(0, 1), (0, 2), (1, 11), (1, 12)];

#[tokio::test]
async fn a_burn_is_paid_once_when_both_groups_signed() {
    let Some(t) = serving("thruput_burn").await else {
        return;
    };
    burn(&t, 20 * XLM, ACCOUNT);
    t.run("thruput").await;
    assert_eq!(asked(&t).await, [0]);
    assert_eq!(of(&t, 0).await["status"], "authorizing");
    // One group, however many of it sign, and half of the other pay nobody.
    sign(&t, 0, 20 * XLM, &[(0, 1), (0, 2), (0, 3), (1, 11)]).await;
    t.run("thruput").await;
    assert!(t.chains.state().thruput.releases.is_empty());
    assert_eq!(asked(&t).await, [0]);

    sign(&t, 0, 20 * XLM, &[(1, 12)]).await;
    assert!(asked(&t).await.is_empty(), "enough signed");
    for _ in 0..3 {
        t.run("thruput").await;
    }
    {
        let s = t.chains.state();
        let [
            Call::Release {
                to,
                units,
                operators,
                cosigners,
                ..
            },
        ] = &s.thruput.releases[..]
        else {
            panic!("one release: {:?}", s.thruput.releases);
        };
        assert_eq!((to.as_str(), *units), (ACCOUNT, 20 * XLM));
        assert_eq!(
            (operators.signatures.len(), cosigners.signatures.len()),
            (2, 2)
        );
    }
    let done = of(&t, 0).await;
    assert_eq!(done["status"], "completed");
    assert_eq!(done["fee"]["units"], "200000");
    assert_eq!(done["received"]["units"], "199800000");
    assert_eq!(done["transaction"]["hash"], hex::encode([8; 32]));
    // Nobody signs for it again.
    let late = attestation(0, 20 * XLM, ACCOUNT, 0, 3, expiry(1));
    assert_eq!(post(&t, late).await, 422);
}

#[tokio::test]
async fn only_signatures_of_this_burn_are_taken() {
    let Some(t) = serving("thruput_signatures").await else {
        return;
    };
    burn(&t, 20 * XLM, ACCOUNT);
    t.run("thruput").await;
    let good = || attestation(0, 20 * XLM, ACCOUNT, 0, 1, expiry(2));
    let changed = |field: &str, value: Value| {
        let mut body = good();
        body[field] = value;
        body
    };
    for (body, status) in [
        (attestation(0, 21 * XLM, ACCOUNT, 0, 1, expiry(2)), 403),
        (attestation(0, 20 * XLM, &contract(5), 0, 1, expiry(2)), 403),
        // An operator who signs for the co-signers, and a stranger.
        (attestation(0, 20 * XLM, ACCOUNT, 1, 1, expiry(2)), 403),
        (attestation(0, 20 * XLM, ACCOUNT, 0, 99, expiry(2)), 403),
        // Another burn, one that is not there, and another escrow.
        (attestation(1, 20 * XLM, ACCOUNT, 0, 1, expiry(2)), 422),
        (changed("number", json!(u64::MAX)), 422),
        (changed("escrow", json!(contract(8))), 422),
        // Too late, too far away, and between the two times of a day.
        (attestation(0, 20 * XLM, ACCOUNT, 0, 1, expiry(0)), 422),
        (attestation(0, 20 * XLM, ACCOUNT, 0, 1, expiry(4)), 422),
        (attestation(0, 20 * XLM, ACCOUNT, 0, 1, expiry(1) + 1), 422),
        (good(), 204),
    ] {
        assert_eq!(post(&t, body.clone()).await, status, "{body}");
    }
}

/// A burn is read again until it is paid. If it is another one then, signatures for what it was count no more.
#[tokio::test]
async fn one_wrong_answer_about_a_burn_does_not_stay() {
    let Some(t) = serving("thruput_wrong_once").await else {
        return;
    };
    let wrong = contract(5);
    burn(&t, 20 * XLM, &wrong);
    t.run("thruput").await;
    for (group, n) in &ALL[..3] {
        let body = attestation(0, 20 * XLM, &wrong, *group, *n, expiry(2));
        assert_eq!(post(&t, body).await, 204);
    }
    let count = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM thruput_attestations")
            .fetch_one(&t.app.db)
            .await
            .expect("a count")
    };
    t.run("thruput").await;
    assert_eq!(count().await, 3, "the same answer changes nothing");

    // The last signature is there when it turns out that there is no such burn.
    let last = attestation(0, 20 * XLM, &wrong, 1, 12, expiry(2));
    assert_eq!(post(&t, last).await, 204);
    let mut burned = t.chains.state().thruput.burns.pop().expect("the burn");
    t.run("thruput").await;
    assert!(t.chains.state().thruput.releases.is_empty());

    burned.recipient = ACCOUNT.into();
    t.chains.state().thruput.burns.push(burned);
    t.run("thruput").await;
    assert_eq!(count().await, 0);
    assert_eq!(of(&t, 0).await["recipient"], ACCOUNT);
    let late = attestation(0, 20 * XLM, &wrong, 1, 12, expiry(2));
    assert_eq!(post(&t, late).await, 403);
    assert_eq!(asked(&t).await, [0]);
    sign(&t, 0, 20 * XLM, &ALL).await;
    for _ in 0..3 {
        t.run("thruput").await;
    }
    let s = t.chains.state();
    let [Call::Release { to, .. }] = &s.thruput.releases[..] else {
        panic!("one release: {:?}", s.thruput.releases);
    };
    assert_eq!(to, ACCOUNT);
}

#[tokio::test]
async fn signatures_that_end_apart_are_no_quorum() {
    let Some(t) = serving("thruput_apart").await else {
        return;
    };
    burn(&t, 20 * XLM, ACCOUNT);
    t.run("thruput").await;
    for (n, ends) in [(1, expiry(1)), (2, expiry(2))] {
        let body = attestation(0, 20 * XLM, ACCOUNT, 0, n, ends);
        assert_eq!(post(&t, body).await, 204);
    }
    sign(&t, 0, 20 * XLM, &ALL[2..]).await;
    t.run("thruput").await;
    assert!(t.chains.state().thruput.releases.is_empty());
    sign(&t, 0, 20 * XLM, &ALL[..2]).await;
    t.run("thruput").await;
    assert_eq!(t.chains.state().thruput.releases.len(), 1);
}

#[tokio::test]
async fn what_cannot_be_paid_waits_and_holds_up_nobody() {
    let Some(t) = serving("thruput_waits").await else {
        return;
    };
    // The first cannot receive, the second is more than can be released, and the third is fine.
    let nobody = contract(5);
    t.chains.state().thruput.missing.insert(nobody.clone());
    burn(&t, 10 * XLM, &nobody);
    burn(&t, 41 * XLM, ACCOUNT);
    burn(&t, 30 * XLM, ACCOUNT);
    t.run("thruput").await;
    assert_eq!(asked(&t).await.len(), 3);
    for (group, n) in ALL {
        let body = attestation(0, 10 * XLM, &nobody, group, n, expiry(2));
        assert_eq!(post(&t, body).await, 204);
    }
    sign(&t, 1, 41 * XLM, &ALL).await;
    sign(&t, 2, 30 * XLM, &ALL).await;
    let run = toketoke_server::work::run(&t.app, "thruput").await;
    assert!(run.is_err(), "the log says that one was refused");
    for (number, status, reason) in [
        (0, "on_hold", json!("refused")),
        (1, "on_hold", json!("limit_reached")),
        (2, "completed", Value::Null),
    ] {
        let burn = of(&t, number).await;
        assert_eq!(
            (&burn["status"], &burn["reason"]),
            (&json!(status), &reason)
        );
    }
    // Not asked about again at once.
    t.run("thruput").await;
    assert_eq!(of(&t, 0).await["reason"], "refused");

    // It opens its account, and the limit has room again.
    t.chains.state().thruput.missing.clear();
    t.chains.state().thruput.available = 60 * XLM;
    sqlx::query("UPDATE thruput_burns SET wait_until = now() - interval '1 second'")
        .execute(&t.app.db)
        .await
        .expect("an update");
    t.run("thruput").await;
    assert_eq!(t.chains.state().thruput.releases.len(), 3);
}

#[tokio::test]
async fn a_stop_of_releases_ends_by_itself() {
    let Some(t) = serving("thruput_stop").await else {
        return;
    };
    burn(&t, 20 * XLM, ACCOUNT);
    t.run("thruput").await;
    sign(&t, 0, 20 * XLM, &ALL).await;
    t.chains.state().thruput.releases_until = u64::MAX / 4;
    t.run("thruput").await;
    assert!(t.chains.state().thruput.releases.is_empty());
    assert_eq!(of(&t, 0).await["reason"], "stopped");
    burn(&t, 5 * XLM, ACCOUNT);
    t.run("thruput").await;
    assert!(asked(&t).await.is_empty(), "nobody signs meanwhile");
    t.chains.state().thruput.releases_until = 1;
    t.run("thruput").await;
    assert_eq!(t.chains.state().thruput.releases.len(), 1);
    assert_eq!(asked(&t).await, [1]);
}

#[tokio::test]
async fn a_server_that_dies_at_any_call_pays_once() {
    for at in 1..40 {
        let Some(t) = serving(&format!("thruput_dies_{at}")).await else {
            return;
        };
        burn(&t, 20 * XLM, ACCOUNT);
        t.run("thruput").await;
        sign(&t, 0, 20 * XLM, &ALL).await;
        {
            let mut s = t.chains.state();
            s.die_at = Some(s.calls + at);
            s.lose_answer = true;
        }
        for _ in 0..2 {
            let app = t.app.clone();
            let pass = async move { toketoke_server::work::run(&app, "thruput").await };
            let _ = tokio::spawn(pass).await;
        }
        t.chains.state().die_at = None;
        t.run("thruput").await;
        t.run("thruput").await;
        assert_eq!(t.chains.state().thruput.releases.len(), 1, "call {at}");
        assert_eq!(of(&t, 0).await["status"], "completed", "call {at}");
    }
}

#[tokio::test]
async fn the_last_signature_wakes_the_worker() {
    let Some(t) = serving("thruput_wakes").await else {
        return;
    };
    burn(&t, 20 * XLM, ACCOUNT);
    t.run("thruput").await;
    toketoke_server::work::seed(&t.app).await.expect("jobs");
    sqlx::query("UPDATE jobs SET run_at = now() + interval '1 hour'")
        .execute(&t.app.db)
        .await
        .expect("an update");
    let due = async || -> bool {
        sqlx::query_scalar("SELECT run_at <= now() FROM jobs WHERE kind = 'thruput'")
            .fetch_one(&t.app.db)
            .await
            .expect("the job")
    };
    sign(&t, 0, 20 * XLM, &ALL[..3]).await;
    assert!(!due().await);
    sign(&t, 0, 20 * XLM, &ALL[3..]).await;
    assert!(due().await);
}

#[tokio::test]
async fn a_lock_is_complete_when_its_tokens_are_made() {
    let Some(t) = serving("thruput_lock").await else {
        return;
    };
    t.chains.state().thruput.lock([2; 32], lock(7 * XLM));
    t.run("thruput").await;
    let path = |n: u8| format!("/v1/thruput/locks/{}", hex::encode([n; 32]));
    assert_eq!(t.get(&path(1)).await.1["status"], "completed");
    let (_, second) = t.get(&path(2)).await;
    assert_eq!(second["status"], "proving");
    assert_eq!(second["sent"]["units"], "80000000");
    assert_eq!(second["recipient"], "1".repeat(32));
    t.chains.state().thruput.paid.insert([2; 32]);
    t.run("thruput").await;
    assert_eq!(t.get(&path(2)).await.1["status"], "completed");
    assert_eq!(t.get(&path(3)).await.0, 404);
    assert_eq!(t.get("/v1/thruput/locks/abc").await.0, 400);
    assert_eq!(t.get("/v1/thruput/burns/0").await.0, 404);
    assert_eq!(t.get("/v1/thruput/burns/first").await.0, 400);
}

#[tokio::test]
async fn a_server_without_it_says_so() {
    let Some(t) = start("thruput_none").await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    for path in ["/v1/thruput", "/v1/thruput/burns/0"] {
        assert_eq!(t.get(path).await.0, 404);
    }
    assert!(t.get("/relay/v1/work").await.1.get("burns").is_none());
    let body = attestation(0, XLM, ACCOUNT, 0, 1, expiry(2));
    assert_eq!(post(&t, body).await, 422);
}
