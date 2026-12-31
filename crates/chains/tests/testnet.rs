//! Reads and writes the public Stellar testnet. Run with `cargo test -p toketoke-chains -- --ignored`.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use toketoke_chains::{
    scval,
    stellar::{
        Http, Key, Memory, Network, Rpc, Sender, Step, call_of, read,
        rpc::Since,
        submit::{self, Fate},
    },
};

const RPC: &str = "https://soroban-testnet.stellar.org";
const PASSPHRASE: &str = "Test SDF Network ; September 2015";
/// The contract of the native asset on testnet.
const XLM: &str = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";

async fn funded(seed: u8) -> Key {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let mut bytes = [seed; 32];
    bytes[..16].copy_from_slice(&now.as_nanos().to_be_bytes());
    let key = Key::from_seed(&bytes);
    let url = format!("https://friendbot.stellar.org/?addr={}", key.address());
    assert!(reqwest::get(url).await.unwrap().status().is_success());
    key
}

#[tokio::test]
#[ignore = "needs the public testnet"]
async fn a_call_is_read_prepared_sent_and_found_again() {
    let rpc = Rpc::new(Http::new(RPC));
    assert_eq!(rpc.passphrase().await.unwrap(), PASSPHRASE);
    let (ledger, decimals) = read(&rpc, XLM, "decimals", vec![]).await.unwrap();
    assert_eq!(decimals, toketoke_chains::stellar::xdr::ScVal::U32(7));

    let (network, from) = (Network::new(PASSPHRASE), funded(1).await);
    let args = |amount| {
        let a = scval::address(&from.address()).unwrap();
        vec![a.clone(), a, scval::i128(amount)]
    };
    let call = call_of(XLM, "transfer", args(5)).unwrap();

    // By hand, as the server does it.
    let attempt = submit::prepare(&rpc, network, &from, &[], &call, 0)
        .await
        .unwrap();
    let again =
        submit::resume(&attempt.xdr, network, attempt.built_at, attempt.valid_until).unwrap();
    assert_eq!(again, attempt);
    let fate = loop {
        match submit::follow(&rpc, network, &from, &attempt)
            .await
            .unwrap()
        {
            Fate::Open => tokio::time::sleep(Duration::from_secs(1)).await,
            fate => break fate,
        }
    };
    assert!(matches!(fate, Fate::Applied { .. }), "{fate:?}");

    // Through the sender.
    let sender = Sender::new(
        Rpc::new(Http::new(RPC)),
        Memory::default(),
        network,
        funded(2).await,
    );
    let step = Step {
        id: "transfer".into(),
        call: call_of(XLM, "transfer", args(7)).unwrap(),
        marker: None,
        reached: |_| false,
        channel: &from,
        signers: vec![],
    };
    let outcome = sender.finish(&step, |p| println!("{p:?}")).await.unwrap();
    assert!(outcome.ledger > ledger);

    let events = rpc
        .events(&[XLM.into()], Since::Ledger(outcome.ledger), 5)
        .await
        .unwrap();
    assert!(!events.events.is_empty());
}
