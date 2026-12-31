extern crate std;

use crate::{
    Config, Error, GuardianRegistry, GuardianRegistryClient, Quorum, SourceEvent, Transfer, message,
};
use ed25519_dalek::{Signer, SigningKey};
use soroban_sdk::{
    Address, BytesN, Env, InvokeError, Vec,
    address_payload::AddressPayload,
    testutils::{Address as _, EnvTestConfig, Ledger},
};
use std::{format, string::String, vec};

const START: u64 = 1_798_600_000;
const VALIDITY: u64 = 86_400;
const RECOVERY: u64 = 30 * 86_400;

struct World {
    env: Env,
    client: GuardianRegistryClient<'static>,
    council: Address,
}

fn quiet_env() -> Env {
    Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    })
}

/// Guardian keys sorted by public key, which is the order the contract stores them in.
fn guardians(seed: u8, n: usize) -> vec::Vec<SigningKey> {
    let mut keys: vec::Vec<_> = (0..n)
        .map(|i| {
            let mut s = [seed; 32];
            s[0] = i as u8;
            SigningKey::from_bytes(&s)
        })
        .collect();
    keys.sort_by_key(|k| k.verifying_key().to_bytes());
    keys
}

fn public(env: &Env, keys: &[SigningKey]) -> Vec<BytesN<32>> {
    let mut v = Vec::new(env);
    for k in keys {
        v.push_back(BytesN::from_array(env, &k.verifying_key().to_bytes()));
    }
    v
}

fn world(keys: &[SigningKey], threshold: u32) -> World {
    let env = quiet_env();
    env.mock_all_auths();
    env.ledger().set_timestamp(START);
    let council = Address::generate(&env);
    let config = Config {
        council: council.clone(),
        max_validity: VALIDITY,
        recovery_delay: RECOVERY,
    };
    let args = (config, public(&env, keys), threshold);
    // With `WASM=<folder>`, the file that would be deployed.
    let id = match std::env::var("WASM") {
        Ok(folder) => {
            let code = std::fs::read(format!("{folder}/guardian_registry.wasm")).unwrap();
            env.register(&code[..], args)
        }
        Err(_) => env.register(GuardianRegistry, args),
    };
    let client = GuardianRegistryClient::new(&env, &id);
    World {
        env,
        client,
        council,
    }
}

fn sign(env: &Env, key: &SigningKey, digest: &BytesN<32>) -> BytesN<64> {
    let message = message::ed25519_message(env, digest).to_array();
    BytesN::from_array(env, &key.sign(&message).to_bytes())
}

fn quorum(env: &Env, keys: &[SigningKey], who: &[u32], digest: &BytesN<32>) -> Quorum {
    let mut signers = 0;
    let mut signatures = Vec::new(env);
    for &i in who {
        signers |= 1 << i;
        signatures.push_back(sign(env, &keys[i as usize], digest));
    }
    Quorum {
        signers,
        signatures,
    }
}

impl World {
    fn transfer(&self, id: u8) -> Transfer {
        let b = |x: u8| BytesN::from_array(&self.env, &[x; 32]);
        Transfer {
            source: SourceEvent {
                network: b(1),
                emitter: b(2),
                id: b(id),
                index: 0,
            },
            asset: b(3),
            amount: 1_000,
            recipient: Address::generate(&self.env),
            guardian_set: self.client.current_set(),
            expiry: self.env.ledger().timestamp() + 3_600,
        }
    }

    fn attest(&self, keys: &[SigningKey], who: &[u32], t: &Transfer) -> Result<(), Failure> {
        let q = quorum(&self.env, keys, who, &self.client.digest(t));
        self.submit(t, &q)
    }

    fn submit(&self, t: &Transfer, q: &Quorum) -> Result<(), Failure> {
        outcome(self.client.try_check(t, q))
    }

    fn rotation(
        &self,
        new: &[SigningKey],
        threshold: u32,
        overlap: u64,
    ) -> (Vec<BytesN<32>>, u64, BytesN<32>) {
        let keys = public(&self.env, new);
        let expiry = self.env.ledger().timestamp() + 600;
        let version = self.client.current_set();
        let digest = self.env.as_contract(&self.client.address, || {
            message::rotation_digest(&self.env, version, &keys, threshold, overlap, expiry)
        });
        (keys, expiry, digest)
    }

    fn rotate(
        &self,
        old: &[SigningKey],
        who: &[u32],
        new: &[SigningKey],
        threshold: u32,
        overlap: u64,
    ) -> Result<(), Failure> {
        let (keys, expiry, digest) = self.rotation(new, threshold, overlap);
        let approvals = quorum(&self.env, old, who, &digest);
        let accept = self.accept(new, &digest);
        outcome(
            self.client
                .try_rotate(&keys, &threshold, &overlap, &expiry, &approvals, &accept),
        )
    }

    fn accept(&self, new: &[SigningKey], digest: &BytesN<32>) -> Vec<BytesN<64>> {
        let mut v = Vec::new(&self.env);
        for k in new {
            v.push_back(sign(&self.env, k, digest));
        }
        v
    }

    fn announce(&self, new: &[SigningKey], threshold: u32) -> Result<(), Failure> {
        outcome(
            self.client
                .try_announce_recovery(&public(&self.env, new), &threshold),
        )
    }

    fn recover(&self, new: &[SigningKey], threshold: u32) -> Result<(), Failure> {
        let (_, expiry, digest) = self.rotation(new, threshold, 0);
        outcome(self.client.try_recover(&expiry, &self.accept(new, &digest)))
    }

    fn advance(&self, seconds: u64) {
        self.env.ledger().with_mut(|l| l.timestamp += seconds);
    }
}

/// A contract error, or a host error such as a signature that does not verify.
#[derive(Debug, PartialEq)]
enum Failure {
    Contract(Error),
    Host,
}

fn outcome<T, C>(
    r: Result<Result<T, C>, Result<soroban_sdk::Error, InvokeError>>,
) -> Result<(), Failure> {
    match r {
        Ok(_) => Ok(()),
        Err(Ok(e)) => Err(Error::try_from(e).map_or(Failure::Host, Failure::Contract)),
        Err(Err(_)) => Err(Failure::Host),
    }
}

fn refused(e: Error) -> Result<(), Failure> {
    Err(Failure::Contract(e))
}

// Encoding

fn vectors() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../crates/attestation/vectors/attestation-v1.json"
    ))
    .unwrap()
}

fn unhex(v: &serde_json::Value) -> vec::Vec<u8> {
    let s = v.as_str().unwrap().trim_start_matches("0x");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn b32(env: &Env, v: &serde_json::Value) -> BytesN<32> {
    BytesN::from_array(env, &unhex(v).try_into().unwrap())
}

fn number<T: core::str::FromStr>(v: &serde_json::Value) -> T
where
    T::Err: core::fmt::Debug,
{
    v.as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("{v}"))
        .parse()
        .unwrap()
}

/// An env whose network id and contract address are the ones the vectors name.
fn vector_env(v: &serde_json::Value) -> (Env, Address) {
    let env = quiet_env();
    env.ledger()
        .set_network_id(unhex(&v["networks"]["stellar testnet"]).try_into().unwrap());
    let id = b32(&env, &v["rotation"]["input"]["destinationContract"]);
    let address = AddressPayload::ContractIdHash(id).to_address(&env);
    let config = Config {
        council: Address::generate(&env),
        max_validity: 1,
        recovery_delay: 1,
    };
    env.register_at(
        &address,
        GuardianRegistry,
        (config, public(&env, &guardians(1, 1)), 1u32),
    );
    (env, address)
}

#[test]
fn matches_the_eip712_vectors() {
    let v = vectors();
    let (env, address) = vector_env(&v);
    let mut checked = 0;
    for case in v["transfers"].as_array().unwrap() {
        let input = &case["input"];
        if input["action"] != 1 {
            continue;
        }
        let xdr = unhex(&input["recipient"]);
        let recipient = match xdr[3] {
            0 => AddressPayload::AccountIdPublicKeyEd25519(BytesN::from_array(
                &env,
                xdr[8..].try_into().unwrap(),
            )),
            _ => AddressPayload::ContractIdHash(BytesN::from_array(
                &env,
                xdr[4..].try_into().unwrap(),
            )),
        }
        .to_address(&env);
        let t = Transfer {
            source: SourceEvent {
                network: b32(&env, &input["source"]["network"]),
                emitter: b32(&env, &input["source"]["emitter"]),
                id: b32(&env, &input["source"]["id"]),
                index: number(&input["source"]["index"]),
            },
            asset: b32(&env, &input["asset"]),
            amount: number(&input["amount"]),
            recipient,
            guardian_set: number(&input["guardianSet"]),
            expiry: number(&input["expiry"]),
        };
        env.as_contract(&address, || {
            let key = message::event_key(&env, &t.source);
            let digest = message::transfer_digest(&env, message::ACTION_MINT, &t, &key);
            assert_eq!(key, b32(&env, &case["eventKey"]));
            assert_eq!(digest, b32(&env, &case["digest"]));
            assert_eq!(
                message::ed25519_message(&env, &digest).to_bytes(),
                b32(&env, &case["ed25519Message"])
            );
        });
        checked += 1;
    }
    assert_eq!(checked, 2);

    let r = &v["rotation"]["input"];
    let mut keys = Vec::new(&env);
    for k in r["keys"].as_array().unwrap() {
        keys.push_back(b32(&env, k));
    }
    env.as_contract(&address, || {
        assert_eq!(
            message::rotation_digest(
                &env,
                number(&r["currentSet"]),
                &keys,
                number(&r["threshold"]),
                number(&r["overlap"]),
                number(&r["expiry"]),
            ),
            b32(&env, &v["rotation"]["digest"])
        );
        assert_eq!(
            message::resignation_digest(&env, &b32(&env, &v["resignation"]["input"]["key"])),
            b32(&env, &v["resignation"]["digest"])
        );
    });
}

// Authorization and quorum

#[test]
fn accepts_exactly_the_threshold() {
    let g = guardians(1, 5);
    let w = world(&g, 3);
    assert_eq!(
        w.attest(&g, &[0, 1], &w.transfer(1)),
        refused(Error::WrongSignatureCount)
    );
    assert_eq!(
        w.attest(&g, &[0, 1, 2, 3], &w.transfer(1)),
        refused(Error::WrongSignatureCount)
    );
    assert_eq!(w.attest(&g, &[0, 2, 4], &w.transfer(1)), Ok(()));
    assert_eq!(w.attest(&g, &[1, 2, 3], &w.transfer(2)), Ok(()));
    let nothing = Transfer {
        amount: 0,
        ..w.transfer(3)
    };
    assert_eq!(
        w.attest(&g, &[0, 1, 2], &nothing),
        refused(Error::ZeroAmount)
    );
}

#[test]
fn every_quorum_of_every_size_works_and_nothing_smaller() {
    for (n, k) in [(3u32, 2u32), (5, 3), (7, 5)] {
        let g = guardians(9, n as usize);
        let w = world(&g, k);
        let mut id = 0;
        for mask in 0u32..1 << n {
            let who: vec::Vec<u32> = (0..n).filter(|i| mask >> i & 1 == 1).collect();
            id += 1;
            let got = w.attest(&g, &who, &w.transfer(id));
            if mask.count_ones() == k {
                assert_eq!(got, Ok(()), "{k} of {n}: {mask:b}");
            } else {
                assert_eq!(
                    got,
                    refused(Error::WrongSignatureCount),
                    "{k} of {n}: {mask:b}"
                );
            }
        }
    }
}

#[test]
fn rejects_signers_outside_the_set() {
    let g = guardians(1, 3);
    let stranger = guardians(7, 3);
    let w = world(&g, 2);
    let t = w.transfer(1);
    let digest = w.client.digest(&t);

    // A stranger's signature placed in a guardian's slot.
    let mut q = quorum(&w.env, &g, &[0, 1], &digest);
    q.signatures.set(1, sign(&w.env, &stranger[0], &digest));
    assert_eq!(w.submit(&t, &q), Err(Failure::Host));

    // A slot past the end of the set.
    let mut q = quorum(&w.env, &g, &[0, 1], &digest);
    q.signers = 0b1001;
    assert_eq!(w.submit(&t, &q), refused(Error::UnknownSigner));

    // One guardian filling two slots.
    let mut q = quorum(&w.env, &g, &[0, 1], &digest);
    q.signatures.set(1, sign(&w.env, &g[0], &digest));
    assert_eq!(w.submit(&t, &q), Err(Failure::Host));

    // Correct signatures in the wrong order.
    let mut q = quorum(&w.env, &g, &[0, 1], &digest);
    let first = q.signatures.get(0).unwrap();
    q.signatures.set(0, q.signatures.get(1).unwrap());
    q.signatures.set(1, first);
    assert_eq!(w.submit(&t, &q), Err(Failure::Host));

    assert_eq!(w.attest(&g, &[0, 1], &t), Ok(()));
}

/// The bitmap is only a claim. A bundle that names k guardians and carries fewer signatures,
/// down to none at all, must fail.
#[test]
fn every_named_signer_must_have_signed() {
    let (g, next) = (guardians(1, 5), guardians(2, 3));
    let w = world(&g, 3);
    let t = w.transfer(1);
    let full = quorum(&w.env, &g, &[0, 1, 2], &w.client.digest(&t));
    for kept in 0..3 {
        let q = Quorum {
            signatures: full.signatures.slice(..kept),
            ..full.clone()
        };
        assert_eq!(
            w.submit(&t, &q),
            refused(Error::WrongSignatureCount),
            "{kept} signatures"
        );
    }
    let mut extra = full.clone();
    extra.signatures.push_back(full.signatures.get(0).unwrap());
    assert_eq!(
        w.submit(&t, &extra),
        refused(Error::WrongSignatureCount),
        "one too many"
    );

    let (keys, expiry, digest) = w.rotation(&next, 2, 0);
    let approvals = quorum(&w.env, &g, &[0, 1, 2], &digest);
    let accept = w.accept(&next, &digest);
    for kept in 0..3 {
        let r = w
            .client
            .try_rotate(&keys, &2, &0, &expiry, &approvals, &accept.slice(..kept));
        assert_eq!(
            outcome(r),
            refused(Error::WrongSignatureCount),
            "{kept} acceptances"
        );
    }
    assert_eq!(w.submit(&t, &full), Ok(()));
}

#[test]
fn every_field_is_signed() {
    let g = guardians(1, 3);
    let w = world(&g, 2);
    let t = w.transfer(1);
    let q = quorum(&w.env, &g, &[0, 1], &w.client.digest(&t));
    let other = BytesN::from_array(&w.env, &[99; 32]);
    let edits: [fn(&mut Transfer, &BytesN<32>, &Env); 9] = [
        |t, o, _| t.source.network = o.clone(),
        |t, o, _| t.source.emitter = o.clone(),
        |t, o, _| t.source.id = o.clone(),
        |t, _, _| t.source.index = 1,
        |t, o, _| t.asset = o.clone(),
        |t, _, _| t.amount += 1,
        |t, _, e| t.recipient = Address::generate(e),
        |t, _, _| t.expiry += 1,
        // Same 32 bytes, read as a contract instead of an account.
        |t, _, e| {
            t.recipient = match AddressPayload::from_address(&t.recipient).unwrap() {
                AddressPayload::ContractIdHash(b) => AddressPayload::AccountIdPublicKeyEd25519(b),
                AddressPayload::AccountIdPublicKeyEd25519(b) => AddressPayload::ContractIdHash(b),
            }
            .to_address(e)
        },
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut changed = t.clone();
        edit(&mut changed, &other, &w.env);
        assert_ne!(changed, t);
        assert_eq!(w.submit(&changed, &q), Err(Failure::Host), "edit {i}");
    }
    assert_eq!(w.submit(&t, &q), Ok(()));
}

// Replay

/// The bridge remembers deposits. If this contract did, anybody could ask it
/// first and leave the bridge with an attestation that is used up.
#[test]
fn asking_twice_gives_the_same_answer() {
    let g = guardians(1, 5);
    let w = world(&g, 3);
    let t = w.transfer(1);
    assert_eq!(w.attest(&g, &[0, 1, 2], &t), Ok(()));
    w.env.set_auths(&[]);
    assert_eq!(w.attest(&g, &[0, 1, 2], &t), Ok(()));
    assert_eq!(w.attest(&g, &[2, 3, 4], &t), Ok(()));
}

#[test]
fn a_signature_is_bound_to_contract_network_action_and_message_type() {
    let g = guardians(1, 3);
    let w = world(&g, 2);
    let t = w.transfer(1);

    // Same guardians, same network, second deployment.
    let config = Config {
        council: w.council.clone(),
        max_validity: VALIDITY,
        recovery_delay: RECOVERY,
    };
    let twin = w
        .env
        .register(GuardianRegistry, (config, public(&w.env, &g), 2u32));
    let twin = GuardianRegistryClient::new(&w.env, &twin);
    let for_twin = quorum(&w.env, &g, &[0, 1], &twin.digest(&t));
    assert_eq!(w.submit(&t, &for_twin), Err(Failure::Host));

    // Same contract address, different network.
    let here = w.env.ledger().network_id();
    w.env.ledger().set_network_id([9; 32]);
    let elsewhere = quorum(&w.env, &g, &[0, 1], &w.client.digest(&t));
    w.env.ledger().set_network_id(here.to_array());
    assert_eq!(w.submit(&t, &elsewhere), Err(Failure::Host));

    // A release attestation for the same event, presented as a mint.
    let release = w.env.as_contract(&w.client.address, || {
        message::transfer_digest(&w.env, 2, &t, &message::event_key(&w.env, &t.source))
    });
    assert_eq!(
        w.submit(&t, &quorum(&w.env, &g, &[0, 1], &release)),
        Err(Failure::Host)
    );

    // Rotation approvals presented as a transfer.
    let (_, _, rotation) = w.rotation(&guardians(2, 3), 2, 0);
    assert_eq!(
        w.submit(&t, &quorum(&w.env, &g, &[0, 1], &rotation)),
        Err(Failure::Host)
    );

    // The bare digest without the SEP-53 envelope.
    let digest = w.client.digest(&t);
    let mut bare = quorum(&w.env, &g, &[0, 1], &digest);
    for i in 0..2 {
        let raw = g[i as usize].sign(&digest.to_array()).to_bytes();
        bare.signatures.set(i, BytesN::from_array(&w.env, &raw));
    }
    assert_eq!(w.submit(&t, &bare), Err(Failure::Host));
}

#[test]
fn an_attestation_expires_and_cannot_live_too_long() {
    let g = guardians(1, 3);
    let w = world(&g, 2);
    let t = w.transfer(1);
    let q = quorum(&w.env, &g, &[0, 1], &w.client.digest(&t));
    let last_second = t.expiry - START;
    w.advance(last_second + 1);
    assert_eq!(w.submit(&t, &q), refused(Error::AttestationExpired));

    let now = w.env.ledger().timestamp();
    let edge = Transfer {
        expiry: now,
        ..w.transfer(2)
    };
    assert_eq!(
        w.attest(&g, &[0, 1], &edge),
        Ok(()),
        "valid through its last second"
    );
    let far = Transfer {
        expiry: now + VALIDITY + 1,
        ..w.transfer(3)
    };
    assert_eq!(w.attest(&g, &[0, 1], &far), refused(Error::ExpiryTooFar));
}

// Lifecycle

#[test]
fn rotation_overlaps_then_closes() {
    let (old, new) = (guardians(1, 3), guardians(2, 5));
    let w = world(&old, 2);
    let in_flight = w.transfer(1);
    let late = w.transfer(2);
    assert_eq!(w.rotate(&old, &[0, 2], &new, 3, 3_600), Ok(()));
    assert_eq!(w.client.current_set(), 2);

    assert_eq!(
        w.attest(&old, &[0, 1], &in_flight),
        Ok(()),
        "old set inside the overlap"
    );
    assert_eq!(
        w.attest(&new, &[0, 1, 2], &w.transfer(3)),
        Ok(()),
        "new set at once"
    );
    // The old quorum is worth nothing against the new set.
    assert_eq!(
        w.attest(&old, &[0, 1], &w.transfer(4)),
        refused(Error::WrongSignatureCount)
    );

    w.advance(3_601);
    let late = Transfer {
        expiry: late.expiry + 7_200,
        ..late
    };
    assert_eq!(w.attest(&old, &[0, 1], &late), refused(Error::SetExpired));
    let resigned = Transfer {
        guardian_set: 2,
        ..late
    };
    assert_eq!(
        w.attest(&new, &[0, 1, 2], &resigned),
        Ok(()),
        "same event, attested again"
    );
}

#[test]
fn rotation_needs_a_quorum_and_every_new_key() {
    let (old, new) = (guardians(1, 3), guardians(2, 3));
    let w = world(&old, 2);
    assert_eq!(
        w.rotate(&old, &[0], &new, 2, 0),
        refused(Error::WrongSignatureCount)
    );
    assert_eq!(w.rotate(&new, &[0, 1], &new, 2, 0), Err(Failure::Host));
    assert_eq!(
        w.rotate(&old, &[0, 1], &new, 1, 0),
        refused(Error::InvalidThreshold)
    );
    assert_eq!(
        w.rotate(&old, &[0, 1], &new, 4, 0),
        refused(Error::InvalidThreshold)
    );
    assert_eq!(
        w.rotate(&old, &[0, 1], &new, 2, VALIDITY + 1),
        refused(Error::OverlapTooLong)
    );

    let crowd = guardians(3, 33);
    assert_eq!(
        w.rotate(&old, &[0, 1], &crowd, 17, 0),
        refused(Error::TooManyGuardians)
    );

    let twice = [new[0].clone(), new[0].clone(), new[1].clone()];
    assert_eq!(
        w.rotate(&old, &[0, 1], &twice, 2, 0),
        refused(Error::KeysNotSorted)
    );

    // A key nobody can sign with.
    let (keys, expiry, digest) = w.rotation(&new, 2, 0);
    let approvals = quorum(&w.env, &old, &[0, 1], &digest);
    let mut accept = w.accept(&new, &digest);
    accept.set(2, sign(&w.env, &old[0], &digest));
    let r = w
        .client
        .try_rotate(&keys, &2, &0, &expiry, &approvals, &accept);
    assert_eq!(outcome(r), Err(Failure::Host));
    assert_eq!(w.client.current_set(), 1);
}

#[test]
fn a_rotation_cannot_be_replayed() {
    let (a, b) = (guardians(1, 3), guardians(2, 3));
    let w = world(&a, 2);
    let (keys, expiry, digest) = w.rotation(&b, 2, 0);
    let approvals = quorum(&w.env, &a, &[0, 1], &digest);
    let accept = w.accept(&b, &digest);
    w.client.rotate(&keys, &2, &0, &expiry, &approvals, &accept);
    assert_eq!(w.rotate(&b, &[0, 1], &a, 2, 0), Ok(()));
    let again = w
        .client
        .try_rotate(&keys, &2, &0, &expiry, &approvals, &accept);
    assert_eq!(
        outcome(again),
        Err(Failure::Host),
        "signed for set 1, current is 3"
    );
}

#[test]
fn an_emergency_rotation_kills_every_earlier_set() {
    let (a, b, c) = (guardians(1, 3), guardians(2, 3), guardians(3, 3));
    let w = world(&a, 2);
    let t = w.transfer(1);
    assert_eq!(w.rotate(&a, &[0, 1], &b, 2, VALIDITY), Ok(()));
    assert_eq!(w.rotate(&b, &[0, 1], &c, 2, 0), Ok(()));
    assert_eq!(
        w.attest(&a, &[0, 1], &t),
        refused(Error::SetExpired),
        "two sets back"
    );
    let t = Transfer {
        guardian_set: 2,
        ..t
    };
    assert_eq!(
        w.attest(&b, &[0, 1], &t),
        refused(Error::SetExpired),
        "one set back"
    );
    let t = Transfer {
        guardian_set: 3,
        ..t
    };
    assert_eq!(w.attest(&c, &[0, 1], &t), Ok(()));
}

#[test]
fn a_revoked_key_stops_counting_everywhere() {
    let g = guardians(1, 5);
    let mut next = g[..4].to_vec();
    next.extend(guardians(2, 1));
    next.sort_by_key(|k| k.verifying_key().to_bytes());
    let w = world(&g, 3);
    let before = w.transfer(1);
    let signed_before = quorum(&w.env, &g, &[0, 1, 2], &w.client.digest(&before));
    assert_eq!(w.rotate(&g, &[0, 1, 2], &next, 3, VALIDITY), Ok(()));

    let bad = public(&w.env, &g).get(0).unwrap();
    w.client.revoke(&bad);
    assert_eq!(
        w.submit(&before, &signed_before),
        refused(Error::RevokedSigner),
        "old set"
    );
    assert_eq!(
        w.attest(&g, &[1, 2, 3], &before),
        Ok(()),
        "others keep working"
    );
    let slot = next
        .iter()
        .position(|k| k.verifying_key().to_bytes() == bad.to_array())
        .unwrap() as u32;
    let mut who: vec::Vec<u32> = (0..5).filter(|i| *i != slot).take(2).collect();
    who.push(slot);
    who.sort();
    assert_eq!(
        w.attest(&next, &who, &w.transfer(2)),
        refused(Error::RevokedSigner),
        "new set"
    );
    let rest: vec::Vec<u32> = (0..5).filter(|i| *i != slot).take(3).collect();
    assert_eq!(
        w.rotate(&next, &rest, &g, 3, 0),
        refused(Error::RevokedKey),
        "cannot return"
    );
}

#[test]
fn the_council_can_remove_but_not_silence_or_seize() {
    let g = guardians(1, 5);
    let w = world(&g, 3);
    let keys = public(&w.env, &g);
    w.client.revoke(&keys.get(0).unwrap());
    let second = outcome(w.client.try_revoke(&keys.get(1).unwrap()));
    assert_eq!(second, refused(Error::WouldBreakQuorum));
    let stranger = public(&w.env, &guardians(8, 1)).get(0).unwrap();
    assert_eq!(
        outcome(w.client.try_revoke(&stranger)),
        refused(Error::NotAGuardian)
    );

    // The council wants the bridge and guardian 1 helps by keeping quiet. The other three are
    // enough to stop it, and to rotate the damage away.
    let takeover = guardians(5, 3);
    assert_eq!(w.announce(&takeover, 2), Ok(()));
    assert_eq!(w.attest(&g, &[2, 3, 4], &w.transfer(1)), Ok(()));
    w.advance(RECOVERY);
    assert_eq!(w.recover(&takeover, 2), refused(Error::NoRecoveryAnnounced));
    assert_eq!(w.rotate(&g, &[2, 3, 4], &guardians(4, 5), 3, 0), Ok(()));
}

#[test]
fn a_guardian_can_always_retire_its_own_key() {
    let g = guardians(1, 3);
    let w = world(&g, 2);
    let keys = public(&w.env, &g);
    let digest = |i: u32| {
        w.env.as_contract(&w.client.address, || {
            message::resignation_digest(&w.env, &keys.get(i).unwrap())
        })
    };
    let forged = sign(&w.env, &g[1], &digest(0));
    assert_eq!(
        outcome(w.client.try_resign(&keys.get(0).unwrap(), &forged)),
        Err(Failure::Host)
    );
    w.client
        .resign(&keys.get(0).unwrap(), &sign(&w.env, &g[0], &digest(0)));
    assert_eq!(w.attest(&g, &[1, 2], &w.transfer(1)), Ok(()));
    // Below the threshold the set halts rather than keep a dead key alive.
    w.client
        .resign(&keys.get(1).unwrap(), &sign(&w.env, &g[1], &digest(1)));
    for who in [[0, 1], [0, 2], [1, 2]] {
        assert_eq!(
            w.attest(&g, &who, &w.transfer(2)),
            refused(Error::RevokedSigner)
        );
    }
}

#[test]
fn a_recovery_is_announced_and_then_waits() {
    let (g, next) = (guardians(1, 3), guardians(2, 3));
    let w = world(&g, 2);
    // A quiet market is not a reason to recover.
    w.advance(10 * RECOVERY);
    assert_eq!(w.recover(&next, 2), refused(Error::NoRecoveryAnnounced));
    assert_eq!(
        w.announce(&next, 1),
        refused(Error::InvalidThreshold),
        "checked at once"
    );
    assert_eq!(w.announce(&next, 2), Ok(()));
    let plan = w.client.recovery().unwrap();
    assert_eq!((plan.keys, plan.threshold), (public(&w.env, &next), 2));
    w.advance(RECOVERY - 1);
    assert_eq!(w.recover(&next, 2), refused(Error::RecoveryTooEarly));
    w.advance(1);
    assert_eq!(
        w.recover(&guardians(6, 3), 2),
        Err(Failure::Host),
        "only the announced set"
    );
    let stale = w.transfer(2);
    assert_eq!(w.recover(&next, 2), Ok(()));
    assert_eq!(w.attest(&g, &[0, 1], &stale), refused(Error::SetExpired));
    // Before anything else happens, because an attestation would clear the announcement too.
    assert_eq!(
        w.recover(&next, 2),
        refused(Error::NoRecoveryAnnounced),
        "once"
    );
    assert_eq!(w.attest(&next, &[0, 1], &w.transfer(3)), Ok(()));
}

/// Every other test pretends that all authorizations are there.
#[test]
fn only_the_council_removes_announces_and_recovers() {
    let (g, next) = (guardians(1, 5), guardians(2, 4));
    let w = world(&g, 3);
    let victim = public(&w.env, &g).get_unchecked(0);
    w.env.set_auths(&[]);
    assert_eq!(outcome(w.client.try_revoke(&victim)), Err(Failure::Host));
    assert_eq!(w.announce(&next, 3), Err(Failure::Host));
    w.env.mock_all_auths();
    assert_eq!(w.announce(&next, 3), Ok(()));
    w.advance(RECOVERY);
    w.env.set_auths(&[]);
    assert_eq!(w.recover(&next, 3), Err(Failure::Host));
    w.env.mock_all_auths();
    assert_eq!(outcome(w.client.try_revoke(&victim)), Ok(()));
    assert_eq!(w.recover(&next, 3), Ok(()));
}

#[test]
fn any_quorum_of_the_current_set_cancels_a_recovery() {
    let (g, next, takeover) = (guardians(1, 3), guardians(2, 3), guardians(3, 3));
    let w = world(&g, 2);
    let announced = |w: &World| w.client.recovery().is_some();

    assert_eq!(w.announce(&takeover, 2), Ok(()));
    assert_eq!(w.attest(&g, &[0, 2], &w.transfer(1)), Ok(()));
    assert!(!announced(&w), "an attestation");

    assert_eq!(w.announce(&takeover, 2), Ok(()));
    let in_flight = w.transfer(2);
    assert_eq!(w.rotate(&g, &[0, 1], &next, 2, 3_600), Ok(()));
    assert!(!announced(&w), "a rotation");

    // The retired set still attests during the overlap. That says nothing about the new one.
    assert_eq!(w.announce(&takeover, 2), Ok(()));
    assert_eq!(w.attest(&g, &[0, 1], &in_flight), Ok(()));
    assert!(announced(&w));
}

/// Attestations can run side by side, and a call that was simulated a while ago
/// still declares the right entries.
#[test]
fn an_attestation_writes_nothing() {
    let g = guardians(1, 3);
    let w = world(&g, 2);
    for id in 1..=8 {
        assert_eq!(w.attest(&g, &[0, 1], &w.transfer(id)), Ok(()));
        assert_eq!(w.env.cost_estimate().resources().write_entries, 0);
        w.advance(RECOVERY / 7);
    }
}

/// Prints the rows of `contracts/README.md`, see `costs.rs` of the bridge.
#[test]
fn costs() {
    let (g, next, last) = (guardians(1, 7), guardians(2, 7), guardians(3, 7));
    let w = world(&g, 5);
    let row = |what: &str| {
        let r = w.env.cost_estimate().resources();
        let (millions, mb) = (
            r.instructions as f64 / 1e6,
            r.mem_bytes as f64 / 1_048_576.0,
        );
        std::println!(
            "| `guardian_registry.{what}` | {millions:.1} | {mb:.1} | {} | {} |",
            r.write_entries,
            r.write_bytes
        );
        assert!(r.instructions < 400_000_000);
    };
    let t = w.transfer(1);
    w.attest(&g, &[0, 1, 2, 3, 4], &t).unwrap();
    row("check");
    w.rotate(&g, &[0, 1, 2, 3, 4], &next, 5, 0).unwrap();
    row("rotate");
    let key = |k: &SigningKey| BytesN::from_array(&w.env, &k.verifying_key().to_bytes());
    w.client.revoke(&key(&next[0]));
    row("revoke");
    let leaving = key(&next[1]);
    let digest = w.env.as_contract(&w.client.address, || {
        message::resignation_digest(&w.env, &leaving)
    });
    w.client.resign(&leaving, &sign(&w.env, &next[1], &digest));
    row("resign");
    w.announce(&last, 5).unwrap();
    row("announce_recovery");
    w.advance(RECOVERY);
    w.recover(&last, 5).unwrap();
    row("recover");
}
