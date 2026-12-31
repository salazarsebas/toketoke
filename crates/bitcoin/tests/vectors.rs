//! `vectors/*.json` comes from the contracts. A program that uses this crate and
//! nothing else has to arrive at the same bytes.

#![allow(clippy::unwrap_used, reason = "a test")]

use serde_json::Value;
use toketoke_bitcoin::hash::{Native, Sha256, sha256d};
use toketoke_bitcoin::payout::{self, OUTPOINT, Outputs, put_output};
use toketoke_bitcoin::script::{self, Group, Locks, Party};

fn bytes(v: &Value) -> Vec<u8> {
    hex::decode(v.as_str().unwrap()).unwrap()
}

fn number(v: &Value) -> u32 {
    u32::try_from(v.as_u64().unwrap()).unwrap()
}

fn party(v: &Value) -> Party {
    match stellar_strkey::Strkey::from_string(v.as_str().unwrap()).unwrap() {
        stellar_strkey::Strkey::PublicKeyEd25519(k) => Party::Account(k.0),
        stellar_strkey::Strkey::Contract(k) => Party::Contract(k.0),
        _ => panic!("neither an account nor a contract"),
    }
}

fn script_pubkey(script: &[u8]) -> Vec<u8> {
    script::p2wsh(&Native.sha256(script)).to_vec()
}

fn check(v: &Value) {
    let keys = |v: &Value| -> Vec<u8> { v.as_array().unwrap().iter().flat_map(bytes).collect() };
    let (operators, cosigners, recovery) = (
        keys(&v["operators"]),
        keys(&v["cosigners"]),
        keys(&v["recovery"]),
    );
    let locks = Locks {
        operators: Group {
            need: 5,
            keys: &operators,
        },
        cosigners: Group {
            need: 2,
            keys: &cosigners,
        },
    };
    let recovery = Group {
        need: 2,
        keys: &recovery,
    };

    let vault = script::vault_script(&locks, &recovery, number(&v["recover_after"]));
    assert_eq!(vault.as_slice(), bytes(&v["vault"]["witness_script"]));
    let vault = script_pubkey(vault.as_slice());
    assert_eq!(vault, bytes(&v["vault"]["script_pubkey"]));

    let network = Native.sha256(v["stellar_network"].as_str().unwrap().as_bytes());
    for d in v["deposits"].as_array().unwrap() {
        let (t, bridge) = (&d["terms"], party(&v["bridge"]));
        let commit = script::deposit_commit(
            &Native,
            &network,
            number(&t["salt"]),
            &bridge,
            &party(&t["to"]),
        );
        let refund = bytes(&t["refund"]).try_into().unwrap();
        let s = script::deposit_script(&locks, &commit, &refund, number(&v["refund_after"]));
        assert_eq!(s.as_slice(), bytes(&d["witness_script"]));
        assert_eq!(script_pubkey(s.as_slice()), bytes(&d["script_pubkey"]));
    }

    let payouts = v["payouts"].as_array().unwrap();
    assert!(payouts.len() >= 3);
    for p in payouts {
        let (mut inputs, mut total) = (vec![], 0);
        for i in p["inputs"].as_array().unwrap() {
            let mut id = bytes(&i["txid"]);
            id.reverse();
            inputs.extend(id);
            inputs.extend(number(&i["vout"]).to_le_bytes());
            total += i["sats"].as_i64().unwrap();
        }
        assert_eq!(inputs.len() % OUTPOINT, 0);
        let (mut payees, count) = (Outputs::new(), number(&p["payees"]));
        for o in p["outputs"].as_array().unwrap().iter().take(count as usize) {
            let sats = o["sats"].as_i64().unwrap();
            put_output(&mut payees, sats, &bytes(&o["script_pubkey"]));
            total -= sats;
        }
        let vault = vault.clone().try_into().unwrap();
        let parts = number(&p["vault_outputs"]);
        let raw = payout::write(&inputs, payees.as_slice(), count, &vault, total, parts);
        assert_eq!(raw.as_slice(), bytes(&p["raw"]), "{}", p["name"]);
        let mut id = sha256d(&Native, raw.as_slice());
        id.reverse();
        assert_eq!(id.to_vec(), bytes(&p["txid"]));
    }
}

#[test]
fn signet() {
    check(&serde_json::from_str(include_str!("../vectors/signet.json")).unwrap());
}

#[test]
fn regtest() {
    check(&serde_json::from_str(include_str!("../vectors/regtest.json")).unwrap());
}
