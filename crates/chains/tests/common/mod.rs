//! What the tests of the three networks have in common: the keys of the test vaults, and a change of them.

use std::time::Duration;

use bitcoin::secp256k1::SecretKey;
use serde_json::Value;
use toketoke_attestation::{Transfer, Word};
use toketoke_bitcoin::script::Party;
use toketoke_chains::vault::{
    Call, Courier, Error, Group, Groups, Release, Signature, guardian, refundable, sign,
};

const VECTORS: &str = include_str!("../../vectors/vault.json");
/// Of the vaults that these tests make. Long enough to see what comes too early, also on Solana, where a transaction is
/// final only after some fifteen seconds.
pub const QUIET: u64 = 40;
pub const DELAY: u64 = 40;

/// The keys of a vault, in the order of the names.
pub struct Holders {
    operators: Vec<SecretKey>,
    cosigners: Vec<SecretKey>,
    recovery: Vec<SecretKey>,
}

impl Holders {
    /// The first guardians of every test vault, and those that follow them.
    pub fn both() -> [Holders; 2] {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        [&vectors, &vectors["next"]].map(|from| {
            let keys = |group: &str| {
                let keys = from[group].as_array().unwrap().iter();
                keys.map(|g| {
                    let key = hex::decode(g["key"].as_str().unwrap()).unwrap();
                    SecretKey::from_slice(&key).unwrap()
                })
                .collect()
            };
            Holders {
                operators: keys("operators"),
                cosigners: keys("cosigners"),
                recovery: keys("recovery"),
            }
        })
    }

    pub fn groups(&self) -> Groups {
        let group = |keys: &[SecretKey]| Group {
            names: keys.iter().map(guardian).collect(),
            quorum: u8::try_from(keys.len() / 2 + 1).unwrap(),
        };
        let mut groups = Groups {
            operators: group(&self.operators),
            cosigners: group(&self.cosigners),
            recovery: group(&self.recovery),
        };
        // 5 of 7, as in production.
        if self.operators.len() == 7 {
            groups.operators.quorum = 5;
        }
        groups
    }

    /// The signatures of all operators and co-signers, in an order that no vault wants.
    pub fn sign(&self, message: &Transfer) -> Vec<Signature> {
        let keys = self.operators.iter().chain(&self.cosigners);
        keys.rev().map(|k| sign(k, &message.digest())).collect()
    }

    fn sign_recovery(&self, message: &Transfer) -> Vec<Signature> {
        let keys = self.recovery.iter().rev();
        keys.map(|k| sign(k, &message.digest())).collect()
    }
}

/// An end that the vault accepts now.
pub async fn expiry(vault: &dyn Courier) -> u64 {
    vault.tip().await.unwrap().1 + 3_600
}

pub async fn sweep(vault: &dyn Courier, by: &Holders, commit: Word, known: u32) -> Call {
    let set = vault.guardians().await.unwrap().set;
    let expiry = expiry(vault).await;
    Call::Sweep {
        commit,
        known,
        expiry,
        signatures: by.sign(&vault.route().sweep(commit, set, expiry)),
    }
}

/// An inner commit, and the one that `refund` can take back.
pub fn refundable_by(vault: &dyn Courier, refund: &Word) -> (Word, Word) {
    let inner = vault
        .route()
        .inner(7, &Party::Account([3; 32]), Some(u64::MAX));
    (inner, refundable(&inner, refund))
}

pub fn refused<T: std::fmt::Debug>(answer: Result<T, Error>, why: &str) {
    match &answer {
        Err(Error::Refused(reason)) if reason.contains(why) => {}
        _ => panic!("not refused with {why:?}: {answer:?}"),
    }
}

/// How one network says no.
pub struct Words {
    pub expired: &'static str,
    pub not_quiet: &'static str,
    pub too_early: &'static str,
    pub again: &'static str,
}

async fn wait_until(vault: &dyn Courier, time: u64, mut pass: impl AsyncFnMut()) {
    for _ in 0..120 {
        if vault.tip().await.unwrap().1 > time {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        pass().await;
    }
    panic!("the time of the chain stands still");
}

/// Hands a vault with coins on, twice: as its guardians do it, and as the recovery holders do. `settle` sends a call
/// until it is applied. `pass` makes the chain's time go on where only transactions do. It ends with the first
/// guardians in place, as set 3.
pub async fn hand_on(
    vault: &dyn Courier,
    settle: impl AsyncFn(Call),
    mut pass: impl AsyncFnMut(),
    recipient: Word,
    units: u64,
    words: Words,
) {
    let [first, next] = Holders::both();
    let route = vault.route();
    let named = next.groups().hash().unwrap();
    let before = vault.keys().await.unwrap();
    assert_eq!((before.guardians.set, before.pending.as_ref()), (1, None));
    assert_eq!(before.guardians.groups, first.groups());
    assert_eq!((before.quiet, before.delay), (QUIET, DELAY));

    // Too few of them, and a time that is too far away.
    let propose = |by: &Holders, groups: Groups, set, expiry| {
        let message = route.propose(groups.hash().unwrap(), set, expiry);
        Call::Propose {
            groups,
            expiry,
            signatures: by.sign(&message),
        }
    };
    let end = expiry(vault).await;
    let mut few = propose(&first, next.groups(), 1, end);
    if let Call::Propose { signatures, .. } = &mut few {
        // All co-signers and four operators.
        signatures.truncate(3 + 4);
    }
    refused(vault.prepare(&few).await, "4 of 5 signatures");
    let far = propose(&first, next.groups(), 1, end + 8 * 86_400);
    refused(vault.prepare(&far).await, words.expired);

    settle(propose(&first, next.groups(), 1, end)).await;
    let keys = vault.keys().await.unwrap();
    let pending = keys.pending.unwrap();
    assert_eq!((pending.groups, pending.recovery), (next.groups(), false));
    assert!(pending.since >= before.active && keys.active >= pending.since);
    assert_eq!(keys.guardians.set, 1);

    let accept = |by: &Holders, named, set, expiry| Call::Accept {
        expiry,
        signatures: by.sign(&route.accept(named, set, expiry)),
    };
    let wrong = accept(&first, named, 1, end);
    refused(vault.prepare(&wrong).await, "0 of ");
    settle(accept(&next, named, 1, end)).await;
    let keys = vault.keys().await.unwrap();
    assert_eq!((keys.guardians.set, keys.pending), (2, None));
    assert_eq!(keys.guardians.groups, next.groups());
    refused(
        vault.prepare(&accept(&next, named, 2, end)).await,
        "pending",
    );

    // What was signed for the first set is worth nothing, by whomever. The next guardians sign the same release again.
    let release = Release {
        id: [66; 32],
        recipient,
        units,
    };
    let pay = |by: &Holders, set| Call::Release {
        release: release.clone(),
        signatures: by.sign(&route.release(&release, set)),
    };
    refused(vault.prepare(&pay(&first, 1)).await, "0 of ");
    refused(vault.prepare(&pay(&next, 1)).await, "0 of ");
    settle(pay(&next, 2)).await;

    // A sign of life. It is no sign that they paid.
    let before = vault.keys().await.unwrap().active;
    wait_until(vault, before, &mut pass).await;
    settle(propose(&next, next.groups(), 2, end)).await;
    let keys = vault.keys().await.unwrap();
    assert!(keys.active > before);
    assert_eq!(keys.pending.unwrap().groups, next.groups());

    // Nobody is there any more, and the recovery holders name the first ones.
    let named = first.groups().hash().unwrap();
    let recover = Call::Recover {
        groups: first.groups(),
        expiry: end,
        signatures: next.sign_recovery(&route.recover(named, 2, end)),
    };
    refused(vault.prepare(&recover).await, words.not_quiet);
    wait_until(vault, keys.active + QUIET, &mut pass).await;
    settle(recover.clone()).await;
    let pending = vault.keys().await.unwrap().pending.unwrap();
    assert_eq!((pending.groups, pending.recovery), (first.groups(), true));
    refused(vault.prepare(&recover).await, words.again);
    let back = accept(&first, named, 2, end);
    refused(vault.prepare(&back).await, words.too_early);
    wait_until(vault, pending.since + DELAY, &mut pass).await;
    settle(back).await;
    let keys = vault.keys().await.unwrap();
    assert_eq!((keys.guardians.set, keys.pending), (3, None));
    assert_eq!(keys.guardians.groups, first.groups());
}
