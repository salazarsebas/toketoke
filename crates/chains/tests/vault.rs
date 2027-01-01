//! The vectors that every vault contract is tested with. `UPDATE_VECTORS=1` writes them again.

#![allow(clippy::unwrap_used)]

use bitcoin::secp256k1::SecretKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use toketoke_attestation::{Transfer, ed25519_message};
use toketoke_bitcoin::script::Party;
use toketoke_chains::vault::{
    Deposit, Group, Groups, Release, Route, guardian, refundable, sign, signer, with_memo, word,
};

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

/// The keys of a vault, sorted by name.
struct Holders {
    operators: Vec<SecretKey>,
    cosigners: Vec<SecretKey>,
    recovery: Vec<SecretKey>,
}

impl Holders {
    fn groups(&self) -> Groups {
        let group = |keys: &[SecretKey]| Group {
            names: keys.iter().map(guardian).collect(),
            quorum: u8::try_from(majority(keys)).unwrap(),
        };
        Groups {
            operators: group(&self.operators),
            cosigners: group(&self.cosigners),
            recovery: group(&self.recovery),
        }
    }

    /// The same fields for every set of keys.
    fn show(&self) -> Value {
        let list = |keys: &[SecretKey]| {
            let show = |k: &SecretKey| json!({ "key": hex::encode(k.secret_bytes()), "address": hex::encode(guardian(k)) });
            keys.iter().map(show).collect::<Vec<_>>()
        };
        let groups = self.groups();
        json!({
            "operators": list(&self.operators),
            "cosigners": list(&self.cosigners),
            "recovery": list(&self.recovery),
            "operator_quorum": groups.operators.quorum,
            "cosigner_quorum": groups.cosigners.quorum,
            "recovery_quorum": groups.recovery.quorum,
            "groups": hex::encode(groups.encode().unwrap()),
            "groups_hash": hex::encode(groups.hash().unwrap()),
        })
    }
}

/// 5 of 7, 2 of 3, 3 of 5: more than half, and for seven the five that we use.
fn majority(keys: &[SecretKey]) -> usize {
    if keys.len() == 7 {
        5
    } else {
        keys.len() / 2 + 1
    }
}

fn signatures(keys: &[SecretKey], digest: &[u8; 32]) -> Vec<String> {
    let signature = |k: &SecretKey| {
        let signature = sign(k, digest);
        assert_eq!(signer(digest, &signature), Some(guardian(k)));
        hex::encode(signature)
    };
    keys.iter().map(signature).collect()
}

/// What the signers of an order see and make: the first of each group, as many as its quorum.
fn order(message: &Transfer, signers: &[(&str, &[SecretKey])]) -> Value {
    let digest = message.digest();
    let mut order = json!({
        "id": hex::encode(message.source.id),
        "guardian_set": message.guardian_set,
        "expiry": message.expiry,
        "digest": hex::encode(digest),
    });
    for (field, keys) in signers {
        order[*field] = json!(signatures(&keys[..majority(keys)], &digest));
    }
    order
}

/// Every order below is good at this time and for six days after it.
const NOW: u64 = 1_800_000_000;
const EXPIRY: u64 = NOW + 6 * 86_400;

const ABOUT: &str = "Messages as the guardians sign them, for the tests of the vault contracts. The keys are public and \
guard nothing. Bytes are hex, addresses of a network are 32 bytes with zeros in front. \
TOP LEVEL: operators, cosigners, recovery: the first keys, each {key, address}, ascending by address. operator_quorum, \
cosigner_quorum, recovery_quorum. groups: the encoded groups. groups_hash: their keccak256. next: a second set of keys \
with the same eight fields. now: a time at which every order is good. \
CASES, one per network: name, stellar_network, gateway, network, vault, coin, asset. release {id, recipient, units} with \
source_key, digest, operator_signatures and cosigner_signatures of the case: the release for guardian set 1, signed by \
all of each group. deposits: [{salt, to, to_kind, memo, inner, refund, commit}], to is a Stellar contract id or an \
account's key, memo a decimal string or null, inner with a memo = sha256(inner without it || memo as 8 bytes \
big-endian), commit = keccak256(inner || refund). credits: [{id, memo, units, recipient, registry, source_id, \
source_index, guardian_set, expiry, digest, ed25519_message}], what guardians attest on Stellar for the deposit id: \
without a memo source_id is id and source_index 0, with one sha256(id || memo as 8 bytes big-endian) and 1. recipient \
is an XDR ScAddress. sweep, propose, accept, recover: {id, guardian_set, expiry, digest, \
operator_signatures, cosigner_signatures}, signed by the first of each group, as many as the quorum. sweep.id is \
deposits[0].commit. The id of the other three is next.groups_hash. accept is signed by the keys of next. recover has \
recovery_signatures of the first recovery holders and no others.";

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
    let first = Holders {
        operators: keys("operator", 7),
        cosigners: keys("cosigner", 3),
        recovery: keys("recovery", 5),
    };
    // Other sizes, so that a contract that forgets to store them fails.
    let next = Holders {
        operators: keys("next operator", 5),
        cosigners: keys("next cosigner", 4),
        recovery: keys("next recovery", 3),
    };
    let named = next.groups().hash().unwrap();
    // The refund address of each network is the one that a release pays.
    let cases = networks.map(|(name, network, vault, coin, recipient)| {
        let route = Route { stellar: hash("Test SDF Network ; September 2015"), gateway: hash("a gateway"), network, vault, coin };
        let release = Release { id: hash("a withdrawal"), recipient, units: 12_345_678 };
        let message = route.release(&release, 1);
        let digest = message.digest();
        let deposit = |memo: Option<u64>| {
            let to = hash("a wallet on Stellar");
            // Only an account can be shared by many customers.
            let (kind, party) = match memo {
                Some(_) => ("account", Party::Account(to)),
                None => ("contract", Party::Contract(to)),
            };
            let inner = route.inner(7, &party, memo);
            let commit = refundable(&inner, &recipient);
            json!({
                "salt": 7,
                "to": hex::encode(to),
                "to_kind": kind,
                "memo": memo.map(|m| m.to_string()),
                "inner": hex::encode(inner),
                "refund": hex::encode(recipient),
                "commit": hex::encode(commit),
            })
        };
        let deposits = [deposit(None), deposit(Some(9_876_543_210_123_456_789))];
        let credits = [None, Some(9_876_543_210_123_456_789)].map(|memo: Option<u64>| {
            let deposit = Deposit { id: hash("a deposit"), commit: [0; 32], units: 23_456_789, tx: String::new() };
            // ScAddress of an account, and its key.
            let recipient = [&[0; 8][..], &hash("an account on Stellar")].concat();
            let registry = hash("a registry");
            let message = route.credit(&deposit, recipient.clone(), memo, registry, 1, EXPIRY);
            let digest = message.digest();
            json!({
                "id": hex::encode(deposit.id),
                "memo": memo.map(|m| m.to_string()),
                "units": deposit.units,
                "recipient": hex::encode(recipient),
                "registry": hex::encode(registry),
                "source_id": hex::encode(message.source.id),
                "source_index": message.source.index,
                "guardian_set": message.guardian_set,
                "expiry": message.expiry,
                "digest": hex::encode(digest),
                "ed25519_message": hex::encode(ed25519_message(&digest)),
            })
        });
        let commit = hex32(deposits[0]["commit"].as_str().unwrap());
        let both = |by: &Holders, message: Transfer| {
            order(&message, &[("operator_signatures", &by.operators), ("cosigner_signatures", &by.cosigners)])
        };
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
            "operator_signatures": signatures(&first.operators, &digest),
            "cosigner_signatures": signatures(&first.cosigners, &digest),
            "deposits": deposits,
            "credits": credits,
            "sweep": both(&first, route.sweep(commit, 1, EXPIRY)),
            "propose": both(&first, route.propose(named, 1, EXPIRY)),
            "accept": both(&next, route.accept(named, 1, EXPIRY)),
            "recover": order(&route.recover(named, 1, EXPIRY), &[("recovery_signatures", &first.recovery)]),
        })
    });
    let mut made = first.show();
    made["about"] = json!(ABOUT);
    made["now"] = json!(NOW);
    made["next"] = next.show();
    made["cases"] = json!(cases);
    made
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
    let digest = route.release(&release, 1).digest();
    let others = [
        Route {
            stellar: [9; 32],
            ..route.clone()
        }
        .release(&release, 1),
        Route {
            gateway: [9; 32],
            ..route.clone()
        }
        .release(&release, 1),
        Route {
            network: [9; 32],
            ..route.clone()
        }
        .release(&release, 1),
        Route {
            vault: [9; 32],
            ..route.clone()
        }
        .release(&release, 1),
        Route {
            coin: vec![],
            ..route.clone()
        }
        .release(&release, 1),
        route.release(
            &Release {
                id: [9; 32],
                ..release.clone()
            },
            1,
        ),
        route.release(
            &Release {
                recipient: [9; 32],
                ..release.clone()
            },
            1,
        ),
        route.release(
            &Release {
                units: 9,
                ..release.clone()
            },
            1,
        ),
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
            .credit(&deposit, vec![7; 32], None, [4; 32], 1, u64::MAX)
            .digest(),
        digest
    );
}

/// Orders of a vault to itself: every kind, commit, set and time is another message, and none is a release.
#[test]
fn an_order_is_for_one_purpose_only() {
    let route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: [3; 32],
        vault: [4; 32],
        coin: vec![5],
    };
    let elsewhere = Route {
        vault: [9; 32],
        ..route.clone()
    };
    let release = Release {
        id: [6; 32],
        recipient: [7; 32],
        units: 8,
    };
    let id = [6; 32];
    let messages = [
        route.sweep(id, 1, 10),
        route.propose(id, 1, 10),
        route.accept(id, 1, 10),
        route.recover(id, 1, 10),
        route.sweep(id, 2, 10),
        route.sweep(id, 1, 11),
        route.sweep([8; 32], 1, 10),
        elsewhere.sweep(id, 1, 10),
        route.release(&release, 1),
        route.release(&release, 2),
    ];
    let digests: std::collections::BTreeSet<_> = messages.iter().map(Transfer::digest).collect();
    assert_eq!(digests.len(), messages.len());
    assert_eq!(route.accept(id, 1, 10).guardian_set, 2);
}

#[test]
fn groups_that_a_vault_refuses_have_no_encoding() {
    let good = Groups {
        operators: Group {
            names: vec![[1; 20], [2; 20], [3; 20]],
            quorum: 2,
        },
        cosigners: Group {
            names: vec![[4; 20]],
            quorum: 1,
        },
        recovery: Group {
            names: vec![[5; 20], [6; 20]],
            quorum: 2,
        },
    };
    let mut expected = vec![2, 1, 2, 3, 1, 2];
    expected.extend((1..=6).flat_map(|n| [n; 20]));
    assert_eq!(good.encode(), Some(expected.clone()));
    assert_eq!(Groups::decode(&expected), Some(good.clone()));
    assert_eq!(Groups::decode(&expected[..expected.len() - 1]), None);
    assert_eq!(Groups::decode(&[&expected[..], &[0]].concat()), None);
    let bad: [fn(&mut Groups); 8] = [
        |g| g.operators.quorum = 1,
        |g| g.operators.quorum = 4,
        |g| g.recovery.quorum = 1,
        |g| g.cosigners = Group::default(),
        |g| g.operators.names.swap(0, 1),
        |g| g.operators.names[1] = [1; 20],
        |g| g.cosigners.names[0] = [1; 20],
        |g| g.recovery.names[0] = [4; 20],
    ];
    for change in bad {
        let mut groups = good.clone();
        change(&mut groups);
        assert_eq!(groups.hash(), None);
    }
}

#[test]
fn an_address_stands_for_its_memo_and_its_refund() {
    let (inner, refund) = ([1; 32], [2; 32]);
    assert_eq!(with_memo(inner, None), inner);
    // Zero is a memo.
    assert_ne!(with_memo(inner, Some(0)), inner);
    assert_ne!(with_memo(inner, Some(0)), with_memo(inner, Some(1)));
    assert_ne!(refundable(&inner, &refund), refundable(&refund, &inner));

    let route = Route {
        stellar: [1; 32],
        gateway: [2; 32],
        network: [3; 32],
        vault: [4; 32],
        coin: vec![5],
    };
    let deposit = Deposit {
        id: [6; 32],
        commit: inner,
        units: 8,
        tx: String::new(),
    };
    let credit = route.credit(&deposit, vec![7; 32], Some(9), [8; 32], 1, 10);
    // The same id, attested as that of a deposit without a memo, is another message.
    let disguised = Deposit {
        id: credit.source.id,
        ..deposit
    };
    let plain = route.credit(&disguised, vec![7; 32], None, [8; 32], 1, 10);
    assert_eq!((plain.source.index, credit.source.index), (0, 1));
    assert_ne!(plain.digest(), credit.digest());
}

/// Every signature has a twin that anybody can compute. The vaults refuse it, so it must not take the place of a good one.
#[test]
fn the_twin_of_a_signature_is_nobodys() {
    let (key, digest) = (SecretKey::from_slice(&[1; 32]).unwrap(), [2; 32]);
    let good = sign(&key, &digest);
    assert_eq!(signer(&digest, &good), Some(guardian(&key)));
    // The order of the curve less `s`, and the other `v`.
    let s = SecretKey::from_slice(&good[32..64]).unwrap().negate();
    let mut twin = good;
    twin[32..64].copy_from_slice(&s.secret_bytes());
    twin[64] = 27 + 28 - good[64];
    assert_eq!(signer(&digest, &twin), None);
}
