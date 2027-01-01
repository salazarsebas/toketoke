#![allow(clippy::unwrap_used)]

mod common;

use common::{LARGE, REAL, Recorded, sha256};
use ed25519_dalek::{Signature, VerifyingKey};
use stellar_xdr::{
    LedgerCloseValueSignature, LedgerHeader, Limits, NodeId, PublicKey, ReadXdr, ScpEnvelope,
    ScpStatementPledges, StellarValue, StellarValueExt, StellarValueProposedValue, Uint256,
    WriteXdr,
};
use toketoke_stellar_proof::header::{Header, made_for};
use toketoke_stellar_proof::statement::{Before, Envelope, LONGEST, read_value};
use toketoke_stellar_proof::xdr::Reader;

fn network() -> [u8; 32] {
    sha256(b"Test SDF Network ; September 2015")
}

fn check(recorded: &Recorded) {
    let header = Header::read(recorded.header).unwrap();
    let theirs = LedgerHeader::from_xdr(recorded.header, Limits::none()).unwrap();
    assert_eq!(header.sequence, theirs.ledger_seq);
    assert_eq!(header.previous, theirs.previous_ledger_hash.0);
    assert_eq!(header.results, theirs.tx_set_result_hash.0);
    assert_eq!(header.results, sha256(recorded.results));
    assert_eq!(made_for(recorded.set).unwrap(), &sha256(recorded.header));

    for statement in recorded.statements {
        let envelope = Envelope::read(statement).unwrap();
        assert_eq!(envelope.decided.sequence, header.sequence + 1);
        assert_eq!(envelope.decided.before, Before::Set(sha256(recorded.set)));
        let mut buffer = [0; LONGEST + 36];
        let message = envelope.message(&network(), &mut buffer);
        let key = VerifyingKey::from_bytes(envelope.validator).unwrap();
        key.verify_strict(message, &Signature::from_bytes(envelope.signature))
            .unwrap();
    }
}

#[test]
fn reads_what_testnet_signed() {
    check(&REAL);
    check(&LARGE);
}

#[test]
fn only_externalize_counts() {
    let real = ScpEnvelope::from_xdr(REAL.statements[0], Limits::none()).unwrap();
    let ScpStatementPledges::Externalize(pledge) = real.statement.pledges.clone() else {
        panic!()
    };
    for pledges in [
        ScpStatementPledges::Prepare(stellar_xdr::ScpStatementPrepare {
            quorum_set_hash: pledge.commit_quorum_set_hash.clone(),
            ballot: pledge.commit.clone(),
            prepared: None,
            prepared_prime: None,
            n_c: 0,
            n_h: 0,
        }),
        ScpStatementPledges::Confirm(stellar_xdr::ScpStatementConfirm {
            ballot: pledge.commit.clone(),
            n_prepared: 1,
            n_commit: 1,
            n_h: 1,
            quorum_set_hash: pledge.commit_quorum_set_hash.clone(),
        }),
        ScpStatementPledges::Nominate(stellar_xdr::ScpNomination {
            quorum_set_hash: pledge.commit_quorum_set_hash.clone(),
            votes: [pledge.commit.value.clone()].try_into().unwrap(),
            accepted: [pledge.commit.value.clone()].try_into().unwrap(),
        }),
    ] {
        let mut other = real.clone();
        other.statement.pledges = pledges;
        assert!(Envelope::read(&other.to_xdr(Limits::none()).unwrap()).is_err());
    }
}

/// Every length, and a byte too many.
#[test]
fn takes_no_other_length() {
    let bytes = REAL.statements[0];
    for length in 0..bytes.len() {
        assert!(Envelope::read(&bytes[..length]).is_err());
    }
    assert!(Envelope::read(&[bytes, &[0; 4]].concat()).is_err());
    // What a header says comes before its sequence, so what is cut behind it does not matter.
    for length in 0..REAL.header.len() {
        if let Ok(header) = Header::read(&REAL.header[..length]) {
            assert_eq!(header, Header::read(REAL.header).unwrap());
        }
    }
}

/// Whatever is changed in a statement is refused, or read like Stellar reads it.
#[test]
fn never_reads_something_else_than_stellar() {
    let bytes = REAL.statements[0];
    for at in 0..bytes.len() {
        for value in 0..=255 {
            let mut changed = bytes.to_vec();
            changed[at] = value;
            let Ok(ours) = Envelope::read(&changed) else {
                continue;
            };
            let theirs = ScpEnvelope::from_xdr(&changed, Limits::none()).unwrap();
            let NodeId(PublicKey::PublicKeyTypeEd25519(Uint256(key))) = theirs.statement.node_id;
            assert_eq!(ours.validator, &key);
            assert_eq!(
                u64::from(ours.decided.sequence),
                theirs.statement.slot_index
            );
            let ScpStatementPledges::Externalize(pledge) = theirs.statement.pledges else {
                panic!()
            };
            let value =
                StellarValue::from_xdr(pledge.commit.value.0.as_slice(), Limits::none()).unwrap();
            assert_eq!(ours.decided.closed, value.close_time.0);
            match ours.decided.before {
                Before::Set(set) => {
                    assert_eq!(set, value.tx_set_hash.0);
                    assert!(matches!(
                        value.ext,
                        StellarValueExt::Signed(_) | StellarValueExt::SignedMs(_)
                    ));
                }
                Before::Header(_) => panic!("the recorded value has a set"),
            }
        }
    }
}

/// The validators can drop a set. Then the value has the hash of the ledger before in it, and no set at all.
#[test]
fn a_dropped_set_names_the_header_itself() {
    let signature = |byte| LedgerCloseValueSignature {
        node_id: NodeId(PublicKey::PublicKeyTypeEd25519(Uint256([byte; 32]))),
        signature: vec![byte; 64].try_into().unwrap(),
    };
    let proposed = StellarValueProposedValue {
        tx_set_hash: stellar_xdr::Hash([3; 32]),
        previous_ledger_hash: stellar_xdr::Hash([4; 32]),
        previous_ledger_version: 30,
        lc_value_signature: signature(5),
    };
    let mut value = StellarValue {
        tx_set_hash: stellar_xdr::Hash([0; 32]),
        close_time: stellar_xdr::TimePoint(1),
        upgrades: Default::default(),
        ext: StellarValueExt::EmptyTxSet(proposed),
    };
    let read = |value: &StellarValue| {
        let bytes = value.to_xdr(Limits::none()).unwrap();
        let mut r = Reader::new(&bytes);
        read_value(&mut r).inspect(|_| r.end().unwrap())
    };
    assert_eq!(read(&value), Ok((1, Before::Header([4; 32]))));
    // A set next to it would be two answers to one question.
    value.tx_set_hash.0[31] = 1;
    assert!(read(&value).is_err());
    value.ext = StellarValueExt::Signed(signature(5));
    assert!(matches!(read(&value), Ok((_, Before::Set(_)))));
    value.ext = StellarValueExt::Basic;
    assert!(read(&value).is_err());
}
