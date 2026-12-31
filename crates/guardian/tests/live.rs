//! Reads a bridge deployed on the public testnet and checks that the guardian and the contracts compute the same.
//! Run with `cargo test -p toketoke-guardian -- --ignored`. `DEPLOYMENT` names another file of `deployments/`.
#![allow(clippy::unwrap_used)]

use toketoke_attestation::Word;
use toketoke_chains::{
    bridge::{Bridge, Terms},
    btc::bitcoin::{OutPoint, Txid, hashes::Hash},
    scval,
    stellar::{Http, Network, Rpc, read, xdr::ScVal},
};
use toketoke_guardian::{
    Ledger, Live, Policy,
    deposit::{self, Facts, Home},
};

#[tokio::test]
#[ignore = "needs the public testnet and a deployment"]
async fn the_guardian_and_the_contracts_agree() {
    let name = std::env::var("DEPLOYMENT").unwrap_or_else(|_| "testnet".into());
    let path = format!(
        "{}/../../deployments/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let text = |pointer: &str| file.pointer(pointer).unwrap().as_str().unwrap().to_string();
    let (url, passphrase) = (text("/stellar/rpc"), text("/stellar/passphrase"));
    let contract = text("/contracts/bridge");

    let ledger = Live::new(&url, &contract);
    let config = ledger.config().await.unwrap();
    assert_eq!(config.registry, text("/contracts/guardian_registry"));
    ledger.stops().await.unwrap();
    ledger.books().await.unwrap();
    ledger.issuer(&config.issuer).await.unwrap();
    let set = ledger.current_set(&config.registry).await.unwrap();
    assert!(
        !ledger
            .guardian_set(&config.registry, set)
            .await
            .unwrap()
            .keys
            .is_empty()
    );
    assert_eq!(ledger.order(&[0; 32]).await.unwrap(), None);
    assert_eq!(ledger.withdrawal(&[0; 32]).await.unwrap(), None);
    assert_eq!(ledger.coin(&[0; 36]).await.unwrap(), None);

    let rpc = Rpc::new(Http::new(&url));
    let bridge = Bridge {
        rpc: &rpc,
        contract: &contract,
    };
    bridge.limits().await.unwrap();
    bridge.light_tip(&config.spv).await.unwrap();

    // The deposit address.
    let home = Home {
        bridge: contract.clone(),
        stellar: Network::new(&passphrase),
        bitcoin: config.bitcoin_network,
        vaults: vec![],
    };
    let terms = Terms {
        version: 0,
        to: text("/accounts/relayer"),
        salt: 1,
        refund: [3; 20],
    };
    let vault = ledger.vault(0).await.unwrap();
    let ours = deposit::witness_script(&home, &Policy::default(), &vault, &terms).unwrap();
    let (theirs, script_pubkey) = bridge.deposit_address(&terms).await.unwrap();
    assert_eq!(ours.as_bytes(), theirs);
    assert_eq!(ours.to_p2wsh().as_bytes(), script_pubkey);

    // The digest that operators sign.
    let facts = Facts {
        outpoint: OutPoint {
            txid: Txid::from_byte_array([4; 32]),
            vout: 1,
        },
        sats: 100_000,
        recipient: terms.to.clone(),
        emitter: [5; 32],
        registry: config.registry.clone(),
        guardian_set: set,
        guardian_keys: vec![],
        vault_operators: vec![],
    };
    let transfer = deposit::transfer(&home, &facts, ledger.now().await.unwrap()).unwrap();
    let bytes = |w: &Word| scval::bytes(w).unwrap();
    let source = scval::structure(vec![
        ("network", bytes(&transfer.source.network)),
        ("emitter", bytes(&transfer.source.emitter)),
        ("id", bytes(&transfer.source.id)),
        ("index", ScVal::U32(transfer.source.index)),
    ]);
    let amount = toketoke_chains::stellar::xdr::UInt128Parts {
        hi: 0,
        lo: facts.sats,
    };
    let argument = scval::structure(vec![
        ("source", source.unwrap()),
        ("asset", bytes(&transfer.asset)),
        ("amount", ScVal::U128(amount)),
        ("recipient", scval::address(&terms.to).unwrap()),
        ("guardian_set", ScVal::U32(transfer.guardian_set)),
        ("expiry", ScVal::U64(transfer.expiry)),
    ]);
    let (_, digest) = read(&rpc, &config.registry, "digest", vec![argument.unwrap()])
        .await
        .unwrap();
    assert_eq!(digest, bytes(&transfer.digest()));
}
