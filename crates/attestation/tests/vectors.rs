// Test code: a malformed vector should stop the run.
#![allow(clippy::unwrap_used, clippy::cast_possible_truncation)]

use ed25519_dalek::{Signature, VerifyingKey};
use k256::ecdsa::{RecoveryId, Signature as Ecdsa, VerifyingKey as K256Key};
use serde_json::Value;
use sha3::{Digest, Keccak256};
use toketoke_attestation::*;

fn vectors() -> Value {
    serde_json::from_str(include_str!("../vectors/attestation-v1.json")).unwrap()
}

fn bytes(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap().trim_start_matches("0x");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn word(v: &Value) -> Word {
    bytes(v).try_into().unwrap()
}

/// Decimal string to a big-endian uint256.
fn uint256(v: &Value) -> Word {
    let mut out = [0u8; 32];
    for digit in v.as_str().unwrap().bytes() {
        let mut carry = (digit - b'0') as u32;
        for byte in out.iter_mut().rev() {
            carry += *byte as u32 * 10;
            *byte = carry as u8;
            carry >>= 8;
        }
        assert_eq!(carry, 0);
    }
    out
}

fn u64_of(v: &Value) -> u64 {
    v.as_u64()
        .unwrap_or_else(|| v.as_str().unwrap().parse().unwrap())
}

fn transfer(input: &Value) -> Transfer {
    Transfer {
        action: if input["action"] == 1 {
            Action::Mint
        } else {
            Action::Release
        },
        source: SourceEvent {
            network: word(&input["source"]["network"]),
            emitter: word(&input["source"]["emitter"]),
            id: word(&input["source"]["id"]),
            index: u64_of(&input["source"]["index"]) as u32,
        },
        destination_network: word(&input["destinationNetwork"]),
        destination_contract: word(&input["destinationContract"]),
        asset: word(&input["asset"]),
        amount: uint256(&input["amount"]),
        recipient: bytes(&input["recipient"]),
        guardian_set: u64_of(&input["guardianSet"]) as u32,
        expiry: u64_of(&input["expiry"]),
    }
}

#[test]
fn digests_match_and_signatures_verify() {
    let v = vectors();
    assert_eq!(domain_separator(), word(&v["domainSeparator"]));
    let cases = v["transfers"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    for case in cases {
        let t = transfer(&case["input"]);
        let digest = t.digest();
        assert_eq!(t.source.key(), word(&case["eventKey"]), "{}", case["name"]);
        assert_eq!(digest, word(&case["digest"]), "{}", case["name"]);

        let message = ed25519_message(&digest);
        assert_eq!(message, word(&case["ed25519Message"]));
        VerifyingKey::from_bytes(&word(&case["ed25519"]["publicKey"]))
            .unwrap()
            .verify_strict(
                &message,
                &Signature::from_slice(&bytes(&case["ed25519"]["signature"])).unwrap(),
            )
            .unwrap();

        let sig = bytes(&case["secp256k1"]["signature"]);
        let recovery = RecoveryId::try_from(sig[64] - 27).unwrap();
        let ecdsa = Ecdsa::from_slice(&sig[..64]).unwrap();
        assert!(ecdsa.normalize_s().is_none(), "low-S only");
        let key = K256Key::recover_from_prehash(&digest, &ecdsa, recovery).unwrap();
        let hash = Keccak256::digest(&key.to_encoded_point(false).as_bytes()[1..]);
        assert_eq!(hash[12..], bytes(&case["secp256k1"]["address"])[..]);
    }
}

#[test]
fn lifecycle_messages_and_asset_ids_match() {
    let v = vectors();
    let r = &v["rotation"]["input"];
    let rotation = Rotation {
        destination_network: word(&r["destinationNetwork"]),
        destination_contract: word(&r["destinationContract"]),
        current_set: u64_of(&r["currentSet"]) as u32,
        keys: r["keys"].as_array().unwrap().iter().map(word).collect(),
        threshold: u64_of(&r["threshold"]) as u32,
        overlap: u64_of(&r["overlap"]),
        expiry: u64_of(&r["expiry"]),
    };
    assert_eq!(rotation.digest(), word(&v["rotation"]["digest"]));

    let i = &v["resignation"]["input"];
    let digest = resignation_digest(
        word(&i["destinationNetwork"]),
        word(&i["destinationContract"]),
        word(&i["key"]),
    );
    assert_eq!(digest, word(&v["resignation"]["digest"]));

    let r = &v["vaultRotation"]["input"];
    let keys = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|k| bytes(k).try_into().unwrap())
            .collect()
    };
    let mut vault = VaultRotation {
        destination_network: word(&r["destinationNetwork"]),
        destination_contract: word(&r["destinationContract"]),
        guardian_set: u64_of(&r["guardianSet"]) as u32,
        current_vault: u64_of(&r["currentVault"]) as u32,
        keys: keys(&r["keys"]),
        threshold: u64_of(&r["threshold"]) as u32,
        cosigner_keys: keys(&r["cosignerKeys"]),
        cosigner_threshold: u64_of(&r["cosignerThreshold"]) as u32,
        recovery_keys: keys(&r["recoveryKeys"]),
        recovery_threshold: u64_of(&r["recoveryThreshold"]) as u32,
        expiry: u64_of(&r["expiry"]),
    };
    let digest = word(&v["vaultRotation"]["digest"]);
    assert_eq!(vault.digest(), digest);
    // The same keys in other groups are another message.
    let moved = vault.cosigner_keys.pop().unwrap();
    vault.keys.push(moved);
    assert_ne!(vault.digest(), digest);
    vault.keys.pop();
    vault.recovery_keys.insert(0, moved);
    assert_ne!(vault.digest(), digest);
    vault.recovery_keys.remove(0);
    vault.cosigner_keys.push(moved);
    assert_eq!(vault.digest(), digest);

    let networks = &v["networks"];
    assert_eq!(
        asset_id(word(&networks["bitcoin signet"]), &[]),
        word(&v["assets"]["signet btc"])
    );
    let usdc = bytes(&Value::from("0x1c7d4b196cb0c7b01d743fbc6116a902379c7238"));
    assert_eq!(
        asset_id(word(&networks["ethereum sepolia"]), &usdc),
        word(&v["assets"]["sepolia usdc"])
    );
}

/// Wanchain 2026: fields of variable length were joined without separators, so one signature
/// covered two payouts. The naive join below collides on purpose; the attestation never does.
#[test]
fn bytes_cannot_move_between_fields() {
    let v = vectors();
    let base = transfer(&v["transfers"][2]["input"]);
    let join = |recipient: &[u8], amount: &str| [recipient, amount.as_bytes()].concat();
    let long = [&base.recipient[..], b"1"].concat();
    assert_eq!(
        join(&base.recipient, "165000"),
        join(&long, "65000"),
        "the naive encoding is ambiguous"
    );

    let amount = |n: u128| {
        let mut w = [0; 32];
        w[16..].copy_from_slice(&n.to_be_bytes());
        w
    };
    let honest = Transfer {
        amount: amount(65_000),
        recipient: long,
        ..base.clone()
    };
    let forged = Transfer {
        amount: amount(165_000),
        ..base.clone()
    };
    assert_ne!(honest.digest(), forged.digest());

    // Padding, truncation and an empty value are all different recipients.
    let mut seen = std::collections::BTreeSet::new();
    for recipient in [vec![], vec![0], vec![0; 20], vec![0; 32], vec![0; 33]] {
        assert!(
            seen.insert(
                Transfer {
                    recipient,
                    ..base.clone()
                }
                .digest()
            )
        );
    }
    // Swapping two words of equal size changes the message too.
    let swapped = Transfer {
        asset: base.destination_contract,
        destination_contract: base.asset,
        ..base.clone()
    };
    assert_ne!(swapped.digest(), base.digest());
    // A key list and the same keys split differently cannot meet: count and threshold are signed.
    let rotation = |keys: Vec<Word>, threshold| Rotation {
        destination_network: [1; 32],
        destination_contract: [2; 32],
        current_set: 1,
        keys,
        threshold,
        overlap: 0,
        expiry: 1,
    };
    assert_ne!(
        rotation(vec![[3; 32], [4; 32]], 2).digest(),
        rotation(vec![[3; 32]], 2).digest()
    );
    assert_ne!(
        rotation(vec![[3; 32], [4; 32]], 2).digest(),
        rotation(vec![[4; 32], [3; 32]], 2).digest()
    );
}

/// A signature for one action is worth nothing for another, and the numbers are in contracts that cannot change.
#[test]
fn every_action_is_another_message() {
    let base = transfer(&vectors()["transfers"][0]["input"]);
    let actions = [
        Action::Mint,
        Action::Release,
        Action::Sweep,
        Action::Propose,
        Action::Accept,
        Action::Recover,
    ];
    assert_eq!(actions.map(|a| a as u8), [1, 2, 3, 4, 5, 6]);
    let digests = actions.map(|action| {
        Transfer {
            action,
            ..base.clone()
        }
        .digest()
    });
    let different: std::collections::BTreeSet<_> = digests.iter().collect();
    assert_eq!(different.len(), actions.len());
}
