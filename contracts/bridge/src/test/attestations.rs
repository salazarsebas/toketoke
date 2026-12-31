//! What the guardians have to agree with before anything is credited.

use super::chain::Tx;
use super::world::*;
use crate::*;

fn deposit(w: &mut World) -> (Terms, Tx) {
    let user = w.user();
    let tx = w.deposit(&user, 5_000_000);
    w.bury(&tx);
    (w.terms(0, &user), tx)
}

/// `code`, but signatures that do not verify are the host's own error.
fn refused(w: &World, terms: &Terms, tx: &Tx, a: &Attestation) -> bool {
    let refused = w.credit_with(terms, tx, a).is_err();
    assert_eq!(w.state(&(tx.id(), 1)).is_none(), refused);
    refused
}

#[test]
fn guardians_have_to_see_the_same_deposit() {
    let mut w = World::new();
    let (terms, tx) = deposit(&mut w);
    let b = |n: u8| BytesN::from_array(&w.env, &[n; 32]);
    type Change<'a> = &'a dyn Fn(&mut guardian_registry::Transfer);
    let changes: [Change; 8] = [
        &|t| t.source.network = b(1),
        &|t| t.source.emitter = b(1),
        &|t| t.source.id = b(1),
        &|t| t.source.index = 0,
        &|t| t.asset = b(1),
        &|t| t.amount += 1,
        &|t| t.recipient = w.stranger.clone(),
        // Signed for one time and handed in for another.
        &|t| t.expiry -= 1,
    ];
    for change in changes {
        let honest = w.seen(&terms.to, &tx);
        let mut other = honest.clone();
        change(&mut other);
        let signed = Attestation {
            expiry: honest.expiry,
            ..w.attest(&other)
        };
        assert!(refused(&w, &terms, &tx, &signed));
    }
    assert!(!refused(
        &w,
        &terms,
        &tx,
        &w.attest(&w.seen(&terms.to, &tx))
    ));
}

#[test]
fn it_takes_a_quorum_that_is_not_out_of_date() {
    let mut w = World::new();
    let (terms, tx) = deposit(&mut w);
    let good = w.attest(&w.seen(&terms.to, &tx));
    let mut four = good.clone();
    four.quorum.signers = 0b1111;
    four.quorum.signatures.pop_back();
    let few = guardian_registry::Error::WrongSignatureCount as u32;
    assert_eq!(code(w.credit_with(&terms, &tx, &four)), few);
    let unknown = Attestation {
        guardian_set: 2,
        ..good.clone()
    };
    let set = guardian_registry::Error::UnknownSet as u32;
    assert_eq!(code(w.credit_with(&terms, &tx, &unknown)), set);
    w.wait(good.expiry - w.env.ledger().timestamp() + 1);
    w.mine_empty(1);
    let old = guardian_registry::Error::AttestationExpired as u32;
    assert_eq!(code(w.credit_with(&terms, &tx, &good)), old);
    // Guardians sign the same deposit again.
    w.try_credit(0, &terms.to, &tx).unwrap().unwrap();
}

/// Checking an attestation uses nothing up, and neither does another deposit.
#[test]
fn nobody_can_use_up_an_attestation() {
    let mut w = World::new();
    let (terms, tx) = deposit(&mut w);
    let (_, other) = deposit(&mut w);
    let seen = w.seen(&terms.to, &tx);
    let signed = w.attest(&seen);
    let quorum = guardian_registry::Quorum {
        signers: signed.quorum.signers,
        signatures: signed.quorum.signatures.clone(),
    };
    w.registry.check(&seen, &quorum);
    assert!(
        w.credit_with(&w.terms(0, &w.stranger), &other, &signed)
            .is_err()
    );
    w.credit_with(&terms, &tx, &signed).unwrap().unwrap();
    assert_eq!(
        code(w.credit_with(&terms, &tx, &signed)),
        Error::AlreadyKnown as u32
    );
}

/// Guardians alone create nothing: there has to be a deposit.
#[test]
fn a_quorum_cannot_make_up_a_deposit() {
    let mut w = World::new();
    let user = w.user();
    let real = w.deposit(&user, 5_000_000);
    let mut fake = real.clone();
    fake.outputs[1].0 = 50_000_000;
    w.bury(&real);
    let a = w.attest(&w.seen(&user, &fake));
    let proof = w.proof(&real.id());
    let r = w
        .bridge
        .try_credit(&w.terms(0, &user), &w.b(&fake.raw()), &1, &proof, &a);
    assert_eq!(code(r), bitcoin_client::Error::NotInBlock as u32);
}

/// Rent for the record of a deposit runs out long before the deposit stops being
/// provable. It is archived then and not forgotten.
#[test]
fn a_deposit_stays_known_after_its_record_is_archived() {
    use soroban_sdk::testutils::Ledger;
    let mut w = World::new();
    let (terms, tx) = deposit(&mut w);
    w.try_credit(0, &terms.to, &tx).unwrap().unwrap();
    w.env
        .ledger()
        .with_mut(|l| l.sequence_number += 10 * l.max_entry_ttl);
    assert_eq!(
        code(w.try_credit(0, &terms.to, &tx)),
        Error::AlreadyKnown as u32
    );
}
