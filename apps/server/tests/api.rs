//! Every answer is checked against the schemas of `docs/api/openapi.yaml`.

#[allow(dead_code)]
mod common;
#[path = "common/thruput.rs"]
#[allow(dead_code)]
mod crossing;
#[path = "common/routes.rs"]
#[allow(dead_code)]
mod routes;

use axum::http::StatusCode;
use common::{ACCOUNT, Test, start, start_with};
use serde_json::{Value, json};
use toketoke_server::chain::fake::{GUARDIAN, attestation_of};

fn document() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api/openapi.yaml");
    serde_yaml_ng::from_str(&std::fs::read_to_string(path).expect("the openapi file"))
        .expect("yaml")
}

fn conforms(schema: Value, value: &Value) {
    let mut schema = schema;
    schema["components"] = document()["components"].clone();
    let validator = jsonschema::validator_for(&schema).expect("a schema");
    let errors: Vec<String> = validator
        .iter_errors(value)
        .map(|e| format!("{} at {}", e, e.instance_path))
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{value}");
}

fn named(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn list(name: &str) -> Value {
    json!({ "type": "object", "required": ["data"], "properties": { "data": { "type": "array", "items": named(name) } } })
}

async fn check(t: &Test, path: &str, schema: Value) -> Value {
    let (status, body) = t.get(path).await;
    assert_eq!(status, 200, "{path}: {body}");
    conforms(schema, &body);
    body
}

#[tokio::test]
async fn answers_match_the_openapi_file() {
    let Some(t) = start("api").await else { return };
    let (status, body) = t.get("/v1/status").await;
    assert_eq!(status, 503, "nothing was read yet");
    conforms(named("Problem"), &body);

    t.run("scan").await;
    t.run("snapshot").await;
    check(&t, "/v1/status", named("NetworkStatus")).await;
    check(&t, "/v1/assets", list("Asset")).await;
    let routes = check(&t, "/v1/routes", list("Route")).await;
    assert_eq!(routes["data"].as_array().map(Vec::len), Some(2));
    check(&t, "/v1/reserves", list("Reserve")).await;

    let quote = json!({
        "asset": "btc",
        "source_chain": "bip122:00000008819873e925422c1ff0f99f7c",
        "destination_chain": "stellar:testnet",
        "amount": { "units": "1000000", "decimals": 8 },
    });
    let (status, body) = t
        .request("POST", "/v1/quotes", Some(quote.clone()), None)
        .await;
    assert_eq!(status, 200, "{body}");
    conforms(named("Quote"), &body);
    assert_eq!(
        body["fee"]["units"], "100",
        "0.10% of 1,000,000 sats, in units of the token"
    );
    let mut wrong = quote;
    wrong["amount"]["decimals"] = json!(7);
    let (status, body) = t.request("POST", "/v1/quotes", Some(wrong), None).await;
    assert_eq!(
        (status.as_u16(), &body["code"]),
        (422, &json!("decimals_mismatch"))
    );
    conforms(named("Problem"), &body);

    let first = t.deposit("order-1").await;
    conforms(named("Transfer"), &first);
    assert_eq!(first["next_action"]["type"], "send_to_address");
    conforms(named("SendToAddress"), &first["next_action"]);
    assert_eq!(
        t.deposit("order-1").await["id"],
        first["id"],
        "the same key is the same transfer"
    );

    let withdrawal = t.withdrawal("order-2").await;
    conforms(named("Transfer"), &withdrawal);
    conforms(named("InvokeStellarContract"), &withdrawal["next_action"]);

    let id = first["id"].as_str().expect("an id");
    check(&t, &format!("/v1/transfers/{id}"), named("TransferDetail")).await;
    // Listed once something arrived.
    let second = t.deposit("order-3").await;
    for transfer in [&first, &second] {
        let address = &transfer["next_action"]["deposit_address"]["address"];
        t.chains.pay(address.as_str().expect("an address"), 150_000);
    }
    t.run("scan").await;
    t.run("watch").await;
    let page = check(&t, "/v1/transfers?limit=1", named("TransferPage")).await;
    let cursor = page["next_cursor"].as_str().expect("a second page");
    check(
        &t,
        &format!("/v1/transfers?limit=1&cursor={cursor}"),
        named("TransferPage"),
    )
    .await;
    let mine = check(
        &t,
        &format!("/v1/transfers?address={ACCOUNT}"),
        named("TransferPage"),
    )
    .await;
    assert_eq!(mine["data"].as_array().map(Vec::len), Some(2));
    let hash = "00".repeat(32);
    let lookup = format!("/v1/transactions/stellar:testnet/{hash}");
    assert_eq!(
        check(&t, &lookup, named("TransactionLookup")).await["result"],
        "not_seen"
    );
    let (status, body) = t.get("/v1/transfers/tr_00000000000000000000000000").await;
    assert_eq!(status, 404);
    conforms(named("Problem"), &body);
}

#[tokio::test]
async fn a_lab_server_names_its_own_chain_and_links_no_explorer() {
    let Some(t) = start_with("lab", &[("BITCOIN_NETWORK", "regtest")]).await else {
        return;
    };
    let chain = "bip122:0f9188f13cb7b2c71f2a335e3a4fc328";
    t.run("scan").await;
    t.run("snapshot").await;
    let status = check(&t, "/v1/status", named("NetworkStatus")).await;
    assert_eq!(status["chains"][0]["chain"], chain);
    assert_eq!(status["chains"][0]["name"], "Bitcoin regtest");
    let assets = check(&t, "/v1/assets", list("Asset")).await;
    assert_eq!(assets["data"][0]["deployments"][0]["chain"], chain);
    let routes = check(&t, "/v1/routes", list("Route")).await;
    assert_eq!(routes["data"][0]["source_chain"], chain);
    let reserves = check(&t, "/v1/reserves", list("Reserve")).await;
    assert_eq!(reserves["data"][0]["external_chain"], chain);
    let lookup = format!("/v1/transactions/{chain}/{}", "00".repeat(32));
    check(&t, &lookup, named("TransactionLookup")).await;
    let signet = lookup.replace(chain, "bip122:00000008819873e925422c1ff0f99f7c");
    assert_eq!(t.get(&signet).await.0, 400);
    assert_eq!(toketoke_server::model::explorer(chain, &[0; 32]), None);
}

#[tokio::test]
async fn answers_about_routes_match_the_openapi_file() {
    let Some((t, networks)) = routes::start_routes("api_routes", &["eth"]).await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let eth = &networks[0];
    let status = check(&t, "/v1/status", named("NetworkStatus")).await;
    assert_eq!(status["directions"][0]["asset"], "btc");
    assert_eq!(status["directions"][2]["asset"], "eth");
    assert_eq!(status["chains"][2]["chain"], "eip155:11155111");
    let assets = check(&t, "/v1/assets", list("Asset")).await;
    assert_eq!(assets["data"][1]["id"], "eth");
    let found = check(&t, "/v1/routes?asset=eth", list("Route")).await;
    assert_eq!(found["data"].as_array().map(Vec::len), Some(2));

    let quote = |units: &str| {
        json!({ "asset": "eth", "source_chain": "eip155:11155111", "destination_chain": "stellar:testnet",
                "amount": { "units": units, "decimals": 18 } })
    };
    let body = Some(quote("2000000000000000000"));
    let (status, body) = t.request("POST", "/v1/quotes", body, None).await;
    assert_eq!(status, 422, "more than one deposit holds: {body}");
    let body = Some(quote("100000000000000000"));
    let (status, body) = t.request("POST", "/v1/quotes", body, None).await;
    assert_eq!(status, 200, "{body}");
    conforms(named("Quote"), &body);
    assert_eq!(body["receive"], json!({ "units": "999000", "decimals": 7 }));
    let body = Some(quote("100000000000000001"));
    let (status, body) = t.request("POST", "/v1/quotes", body, None).await;
    assert_eq!(
        (status.as_u16(), &body["code"]),
        (422, &json!("decimals_mismatch"))
    );

    let deposit = eth.deposit(&t, "in", ACCOUNT, 500_000).await;
    conforms(named("Transfer"), &deposit);
    conforms(named("SendToAddress"), &deposit["next_action"]);
    let withdrawal = eth.withdrawal(&t, "out", 200_000).await;
    conforms(named("Transfer"), &withdrawal);
    conforms(named("InvokeStellarContract"), &withdrawal["next_action"]);
    eth.vault.pay(routes::address(&deposit), 500_000);
    routes::burn(&t, eth, &withdrawal, 200_000).await;
    routes::settle(&t, &networks).await;
    for transfer in [&deposit, &withdrawal] {
        let id = transfer["id"].as_str().expect("an id");
        let done = check(&t, &format!("/v1/transfers/{id}"), named("TransferDetail")).await;
        assert_eq!(done["status"], "completed", "{done}");
        let hash = done["source_transaction"]["hash"].as_str().expect("a hash");
        let chain = done["source_chain"].as_str().expect("a chain");
        let path = format!("/v1/transactions/{chain}/{hash}");
        let found = check(&t, &path, named("TransactionLookup")).await;
        assert_eq!(found["result"], "tracked");
    }
    check(&t, "/v1/transfers", named("TransferPage")).await;
    let reserves = check(&t, "/v1/reserves", list("Reserve")).await;
    assert_eq!(reserves["data"][1]["status"], "covered", "{reserves}");
}

#[tokio::test]
async fn answers_about_thruput_match_the_openapi_file() {
    let Some(t) = crossing::serving("api_thruput").await else {
        return;
    };
    assert_eq!(t.get("/v1/thruput").await.0, 503, "nothing was read yet");
    for paid in [20, 30] {
        t.chains
            .state()
            .thruput
            .burns
            .push(toketoke_server::thruput::Burn {
                owner: [3; 32],
                recipient: ACCOUNT.into(),
                units: paid * crossing::XLM,
                at: 1_700_000_000,
            });
    }
    let released = toketoke_server::thruput::Event::Released {
        id: [0; 32],
        fee: 9,
        tx: [8; 32],
    };
    t.chains.state().thruput.released.insert([0; 32]);
    t.chains.state().thruput.events.push(released);
    t.run("thruput").await;
    let found = check(&t, "/v1/thruput", named("Thruput")).await;
    assert_eq!(found["to_stellar"]["available"]["units"], "400000000");
    assert_eq!(found["locked"]["units"], "800000000");
    assert_eq!(found["supply"]["units"], "500000000");
    let lock = format!("/v1/thruput/locks/{}", hex::encode([1; 32]));
    check(&t, &lock, named("ThruputLock")).await;
    for (number, status) in [(0, "completed"), (1, "authorizing")] {
        let path = format!("/v1/thruput/burns/{number}");
        let burn = check(&t, &path, named("ThruputBurn")).await;
        assert_eq!(burn["status"], status);
    }
}

#[tokio::test]
async fn relay_takes_only_good_signatures() {
    let Some(t) = start("relay").await else {
        return;
    };
    t.run("snapshot").await;
    let transfer = t.deposit("order-1").await;
    let address = transfer["next_action"]["deposit_address"]["address"]
        .as_str()
        .expect("an address");
    let txid = t.chains.pay(address, 150_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    t.run("snapshot").await;

    let (_, work) = t.get("/relay/v1/work").await;
    let shown = work["deposits"][0]["txid"]
        .as_str()
        .expect("work to do")
        .to_owned();
    let mut reversed = txid;
    reversed.reverse();
    assert_eq!(shown, hex::encode(reversed), "display order");

    let mut signed = json!({
        "txid": shown, "vout": 0, "guardian_set": 1, "expiry": common::expiry(2),
        "key": hex::encode(GUARDIAN), "signature": hex::encode([0; 32]),
    });
    let (status, _) = t
        .request("POST", "/relay/v1/attestations", Some(signed.clone()), None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    signed["signature"] = json!(hex::encode(attestation_of(&GUARDIAN, &txid)));
    // Past, at a time that fits no other signature, and too far ahead.
    for expiry in [common::expiry(0), common::expiry(2) - 1, common::expiry(4)] {
        let mut other = signed.clone();
        other["expiry"] = json!(expiry);
        let path = "/relay/v1/attestations";
        let (status, _) = t.request("POST", path, Some(other), None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{expiry}");
    }
    let (status, body) = t
        .request("POST", "/relay/v1/attestations", Some(signed), None)
        .await;
    assert_eq!(status, 204, "{body}");
    let (_, work) = t.get("/relay/v1/work").await;
    assert_eq!(work["deposits"], json!([]), "the quorum is complete");
}

#[tokio::test]
async fn requests_that_cost_us_a_question_to_a_chain_are_few() {
    let limits = [("READS_PER_MINUTE", "5"), ("WRITES_PER_MINUTE", "4")];
    let Some(t) = start_with("limits", &limits).await else {
        return;
    };
    t.run("scan").await;
    t.run("snapshot").await;
    let deposit = t.deposit("signed").await;
    let status = async |path: &str| t.get(path).await.0;
    for _ in 0..5 {
        assert_eq!(status("/v1/assets").await, StatusCode::OK);
    }
    let (over, body) = t.get("/v1/assets").await;
    assert_eq!(over, StatusCode::TOO_MANY_REQUESTS);
    conforms(named("Problem"), &body);
    // Looking for a transaction counts with the writes.
    let lookup = format!("/v1/transactions/stellar:testnet/{}", "00".repeat(32));
    for _ in 0..3 {
        assert_eq!(status(&lookup).await, StatusCode::OK);
    }
    for method in ["GET", "HEAD"] {
        let (over, _) = t.request(method, &lookup, None, None).await;
        assert_eq!(over, StatusCode::TOO_MANY_REQUESTS, "{method}");
    }
    // Signatures cost several questions each, also when they are wrong and all sent at once.
    let paid = &deposit["next_action"]["deposit_address"]["address"];
    let txid = t.chains.pay(paid.as_str().expect("an address"), 150_000);
    t.chains.mine(3);
    t.run("scan").await;
    t.run("watch").await;
    let mut display = txid;
    display.reverse();
    let wrong = json!({ "txid": hex::encode(display), "vout": 0, "guardian_set": 0, "expiry": common::expiry(2),
        "key": "01", "signature": "00" });
    let late = json!({ "order": "00".repeat(32), "key": "02", "signatures": [] });
    let send = async |path: &'static str, body: &Value| {
        t.request("POST", path, Some(body.clone()), None).await.0
    };
    // One that is only late does not count.
    for _ in 0..80 {
        let answer = send("/relay/v1/signatures", &late).await;
        assert_eq!(answer, StatusCode::UNPROCESSABLE_ENTITY);
    }
    // Nor do those that were turned away because too many were on their way.
    for _ in 0..4 {
        futures_util::future::join_all((0..80).map(|_| send("/relay/v1/signatures", &late))).await;
    }
    let answer = send("/relay/v1/signatures", &late).await;
    assert_eq!(answer, StatusCode::UNPROCESSABLE_ENTITY);
    let all = (0..80).map(|_| send("/relay/v1/attestations", &wrong));
    let answers = futures_util::future::join_all(all).await;
    let refused = answers.iter().filter(|s| **s == StatusCode::FORBIDDEN);
    assert_eq!(refused.count(), 60, "{answers:?}");
    let again = send("/relay/v1/attestations", &wrong).await;
    assert_eq!(again, StatusCode::TOO_MANY_REQUESTS);
}

#[test]
fn a_connect_source_cannot_change_the_policy() {
    let config = |value: &str| {
        toketoke_server::config::Config::from(|n| match n {
            "DATABASE_URL" => Some("postgres://localhost/x".into()),
            "CONNECT_SOURCES" => Some(value.into()),
            _ => None,
        })
    };
    assert!(config("https://rpc.example.org http://127.0.0.1:8000").is_ok());
    for bad in ["https://a.example; script-src *", "*", "https://", "a\nb"] {
        assert!(config(bad).is_err(), "{bad}");
    }
}
