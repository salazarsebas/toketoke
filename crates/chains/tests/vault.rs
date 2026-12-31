//! The vectors that every vault contract is tested with. `UPDATE_VECTORS=1` writes them again.

#![allow(clippy::unwrap_used)]

use bitcoin::secp256k1::SecretKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toketoke_chains::vault::{Deposit, Release, Route, guardian, sign, signer, word};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/vault.json");

fn hash(text: &str) -> [u8; 32] {
    Sha256::digest(text).into()
}

fn felt(text: &str) -> [u8; 32] {
    let mut word = [0; 32];
    word[32 - text.len()..].copy_from_slice(text.as_bytes());
    word
}

fn hex32(text: &str) -> [u8; 32] {
    let mut word = [0; 32];
    let bytes = hex::decode(text).unwrap();
    word[32 - bytes.len()..].copy_from_slice(&bytes);
    word
}

/// The keys of the test vaults. Anybody can compute them, so they guard nothing.
fn keys(group: &str, size: usize) -> Vec<SecretKey> {
    let mut keys: Vec<_> = (1..=size)
        .map(|n| SecretKey::from_slice(&hash(&format!("toketoke test {group} {n}"))).unwrap())
        .collect();
    keys.sort_by_key(guardian);
    keys
}

fn vectors() -> Value {
    let strk = hex32("04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d");
    let networks = [
        (
            "ethereum",
            word(11_155_111),
            hex32("5fbdb2315678afecb367f032d93f642f64180aa3"),
            vec![],
            hex32("70997970c51812dc3a010c7d01b50e0d17dc79c8"),
        ),
        (
            "solana",
            hash("a genesis block"),
            hash("a vault on Solana"),
            vec![],
            hash("a wallet on Solana"),
        ),
        (
            "starknet",
            felt("SN_SEPOLIA"),
            hex32("02c0ffee"),
            strk.to_vec(),
            hex32("0123456789abcdef"),
        ),
    ];
    let (operators, cosigners) = (keys("operator", 7), keys("cosigner", 3));
    let list = |keys: &[SecretKey]| {
        let show = |k: &SecretKey| json!({ "key": hex::encode(k.secret_bytes()), "address": hex::encode(guardian(k)) });
        keys.iter().map(show).collect::<Vec<_>>()
    };
    let cases = networks.map(|(name, network, vault, coin, recipient)| {
        let route = Route { stellar: hash("Test SDF Network ; September 2015"), gateway: hash("a gateway"), network, vault, coin };
        let release = Release { id: hash("a withdrawal"), recipient, units: 12_345_678 };
        let message = route.release(&release);
        let digest = message.digest();
        let signatures = |keys: &[SecretKey]| keys.iter().map(|k| {
            let signature = sign(k, &digest);
            assert_eq!(signer(&digest, &signature), Some(guardian(k)));
            hex::encode(signature)
        }).collect::<Vec<_>>();
        json!({
            "name": name,
            "stellar_network": hex::encode(route.stellar),
            "gateway": hex::encode(route.gateway),
            "network": hex::encode(route.network),
            "vault": hex::encode(route.vault),
            "coin": hex::encode(&route.coin),
            "asset": hex::encode(route.asset()),
            "release": { "id": hex::encode(release.id), "recipient": hex::encode(release.recipient), "units": release.units },
            "source_key": hex::encode(message.source.key()),
            "digest": hex::encode(digest),
            "operator_signatures": signatures(&operators),
            "cosigner_signatures": signatures(&cosigners),
        })
    });
    json!({
        "about": "Releases as the guardians sign them, for the tests of the vault contracts. The keys are public and guard nothing.",
        "operators": list(&operators),
        "cosigners": list(&cosigners),
        "cases": cases,
    })
}

#[test]
fn the_vectors_are_what_this_code_makes() {
    let made = vectors();
    if std::env::var_os("UPDATE_VECTORS").is_some() {
        std::fs::write(
            FILE,
            format!("{}\n", serde_json::to_string_pretty(&made).unwrap()),
        )
        .unwrap();
    }
    let kept: Value = serde_json::from_slice(&std::fs::read(FILE).unwrap()).unwrap();
    assert_eq!(kept, made);
}

/// Every part of a release changes what is signed.
#[test]
fn a_signature_is_for_one_release_only() {
    let route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: [3; 32],
        vault: [4; 32],
        coin: vec![5],
    };
    let release = Release {
        id: [6; 32],
        recipient: [7; 32],
        units: 8,
    };
    let digest = route.release(&release).digest();
    let others = [
        Route {
            stellar: [9; 32],
            ..route.clone()
        }
        .release(&release),
        Route {
            gateway: [9; 32],
            ..route.clone()
        }
        .release(&release),
        Route {
            network: [9; 32],
            ..route.clone()
        }
        .release(&release),
        Route {
            vault: [9; 32],
            ..route.clone()
        }
        .release(&release),
        Route {
            coin: vec![],
            ..route.clone()
        }
        .release(&release),
        route.release(&Release {
            id: [9; 32],
            ..release.clone()
        }),
        route.release(&Release {
            recipient: [9; 32],
            ..release.clone()
        }),
        route.release(&Release {
            units: 9,
            ..release.clone()
        }),
    ];
    for other in others {
        assert_ne!(other.digest(), digest);
    }
    let deposit = Deposit {
        id: release.id,
        commit: [0; 32],
        units: 8,
        tx: String::new(),
    };
    assert_ne!(
        route
            .credit(&deposit, vec![7; 32], [4; 32], 1, u64::MAX)
            .digest(),
        digest
    );
}
