#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

mod common;

use arbitrary::{Arbitrary, Unstructured};
use common::{OUTCOME, noise};
use stellar_xdr::{
    ContractEvent, ContractEventBody, ContractEventType, ContractEventV0, ContractId,
    ExtensionPoint, Hash, Int128Parts, InvokeHostFunctionSuccessPreImage, Limits, ReadXdr, ScBytes,
    ScMap, ScMapEntry, ScSymbol, ScVal, WriteXdr,
};
use toketoke_stellar_proof::Malformed;
use toketoke_stellar_proof::event::{Lock, lock};

const ESCROW: [u8; 32] = [0xe5; 32];

fn symbol(name: &str) -> ScVal {
    ScVal::Symbol(ScSymbol(name.try_into().unwrap()))
}

fn bytes(value: &[u8]) -> ScVal {
    ScVal::Bytes(ScBytes(value.to_vec().try_into().unwrap()))
}

fn data(fields: &[(&str, ScVal)]) -> ScVal {
    let entries: Vec<_> = fields
        .iter()
        .map(|(key, val)| ScMapEntry {
            key: symbol(key),
            val: val.clone(),
        })
        .collect();
    ScVal::Map(Some(ScMap(entries.try_into().unwrap())))
}

fn event(contract: [u8; 32], topics: &[ScVal], data: ScVal) -> ContractEvent {
    ContractEvent {
        ext: ExtensionPoint::V0,
        contract_id: Some(ContractId(Hash(contract))),
        type_: ContractEventType::Contract,
        body: ContractEventBody::V0(ContractEventV0 {
            topics: topics.to_vec().try_into().unwrap(),
            data,
        }),
    }
}

const UNITS: i128 = 123_456_789;

fn units(value: i128) -> ScVal {
    ScVal::I128(Int128Parts {
        hi: (value >> 64) as i64,
        lo: value as u64,
    })
}

fn good() -> ContractEvent {
    event(
        ESCROW,
        &[symbol("locked")],
        data(&[
            ("id", bytes(&[1; 32])),
            ("recipient", bytes(&[2; 32])),
            ("units", units(UNITS)),
        ]),
    )
}

fn outcome(value: ScVal, events: &[ContractEvent]) -> Vec<u8> {
    let all = InvokeHostFunctionSuccessPreImage {
        return_value: value,
        events: events.to_vec().try_into().unwrap(),
    };
    all.to_xdr(Limits::none()).unwrap()
}

#[test]
fn finds_the_lock() {
    let expected = Lock {
        id: [1; 32],
        recipient: [2; 32],
        units: UNITS,
    };
    let noise = event([1; 32], &[symbol("transfer")], units(5));
    let bytes = outcome(ScVal::Void, &[noise.clone(), good(), noise, good()]);
    assert_eq!(lock(&bytes, 1, &ESCROW), Ok(expected));
    assert_eq!(lock(&bytes, 3, &ESCROW), Ok(expected));
    for index in [0, 2, 4, u32::MAX] {
        assert_eq!(lock(&bytes, index, &ESCROW), Err(Malformed));
    }
    assert!(lock(&bytes, 1, &[1; 32]).is_err());
    for length in 0..bytes.len() {
        assert!(lock(&bytes[..length], 1, &ESCROW).is_err());
    }
    assert!(lock(&[&bytes[..], &[0; 4]].concat(), 1, &ESCROW).is_err());
}

#[test]
fn reads_what_testnet_returned() {
    let theirs = InvokeHostFunctionSuccessPreImage::from_xdr(OUTCOME, Limits::none()).unwrap();
    assert_eq!(theirs.events.len(), 2);
    // No lock in there. Each of the two is read to its end before that is known, and so is the rest.
    for index in 0..2 {
        let contract = theirs.events[index].contract_id.as_ref().unwrap().0.0;
        assert!(lock(OUTCOME, index as u32, &contract).is_err());
    }
    // With ours at the end of them it is found, so they were read right.
    let mut events = theirs.events.to_vec();
    events.push(good());
    assert!(lock(&outcome(theirs.return_value, &events), 2, &ESCROW).is_ok());
}

#[test]
fn only_this_event_is_a_lock() {
    let id = || ("id", bytes(&[1; 32]));
    let recipient = || ("recipient", bytes(&[2; 32]));
    let amount = || ("units", units(UNITS));
    let locked = &[symbol("locked")][..];
    let fields = data(&[id(), recipient(), amount()]);
    let mut system = good();
    system.type_ = ContractEventType::System;
    let mut diagnostic = good();
    diagnostic.type_ = ContractEventType::Diagnostic;
    let mut nobody = good();
    nobody.contract_id = None;
    for bad in [
        system,
        diagnostic,
        nobody,
        event([1; 32], locked, fields.clone()),
        event(ESCROW, &[], fields.clone()),
        event(ESCROW, &[symbol("released")], fields.clone()),
        event(ESCROW, &[symbol("lockedx")], fields.clone()),
        event(
            ESCROW,
            &[symbol("locked"), symbol("locked")],
            fields.clone(),
        ),
        event(
            ESCROW,
            &[ScVal::String(stellar_xdr::ScString(
                "locked".try_into().unwrap(),
            ))],
            fields,
        ),
        event(ESCROW, locked, data(&[recipient(), id(), amount()])),
        event(ESCROW, locked, data(&[id(), recipient()])),
        event(
            ESCROW,
            locked,
            data(&[id(), recipient(), amount(), amount()]),
        ),
        event(
            ESCROW,
            locked,
            data(&[("id", bytes(&[1; 31])), recipient(), amount()]),
        ),
        event(
            ESCROW,
            locked,
            data(&[id(), ("recipient", bytes(&[2; 33])), amount()]),
        ),
        event(
            ESCROW,
            locked,
            data(&[
                id(),
                recipient(),
                (
                    "units",
                    ScVal::U128(stellar_xdr::UInt128Parts { hi: 0, lo: 5 }),
                ),
            ]),
        ),
        event(ESCROW, locked, units(UNITS)),
        event(ESCROW, locked, ScVal::Map(None)),
    ] {
        assert!(
            lock(
                &outcome(ScVal::Void, std::slice::from_ref(&bad)),
                0,
                &ESCROW
            )
            .is_err(),
            "{bad:?}"
        );
    }
}

/// Amounts of zero or less are for the contract to refuse, and have to arrive there as what they are.
#[test]
fn reads_any_amount() {
    for value in [i128::MIN, -1, 0, 1, i128::from(i64::MAX), i128::MAX] {
        let event = event(
            ESCROW,
            &[symbol("locked")],
            data(&[
                ("id", bytes(&[1; 32])),
                ("recipient", bytes(&[2; 32])),
                ("units", units(value)),
            ]),
        );
        assert_eq!(
            lock(&outcome(ScVal::Void, &[event]), 0, &ESCROW)
                .unwrap()
                .units,
            value
        );
    }
}

/// Another contract can write our event, byte for byte, into whatever it returns or announces.
#[test]
fn nothing_inside_of_an_event_is_one() {
    let hidden = good().to_xdr(Limits::none()).unwrap();
    let list = [&[0, 0, 0, 1][..], &hidden].concat();
    for padding in 0..4 {
        let inside = bytes(&[vec![0; padding], list.clone()].concat());
        let other = event([1; 32], std::slice::from_ref(&inside), inside.clone());
        let all = outcome(inside, &[other]);
        for index in 0..4 {
            assert!(lock(&all, index, &ESCROW).is_err());
        }
    }
}

/// A million lists inside of each other cost no stack.
#[test]
fn depth_does_not_matter() {
    let deep: Vec<u8> = [0, 0, 0, 16, 0, 0, 0, 1, 0, 0, 0, 1].repeat(1_000_000);
    assert!(lock(&deep, 0, &ESCROW).is_err());
    let list = outcome(ScVal::Void, &[good()])[4..].to_vec();
    assert!(lock(&[deep, vec![0, 0, 0, 1], list].concat(), 0, &ESCROW).is_ok());
}

/// Whether a contract on Stellar can have a value like this. The others are keys of the ledger.
fn possible(value: &ScVal) -> bool {
    match value {
        ScVal::Vec(Some(list)) => list.iter().all(possible),
        ScVal::Map(Some(map)) => map
            .iter()
            .all(|entry| possible(&entry.key) && possible(&entry.val)),
        ScVal::Vec(None) | ScVal::Map(None) => false,
        ScVal::ContractInstance(_)
        | ScVal::LedgerKeyContractInstance
        | ScVal::LedgerKeyNonce(_) => false,
        _ => true,
    }
}

#[test]
fn agrees_with_stellar_about_any_outcome() {
    let (mut good_ones, mut bad_ones) = (0, 0);
    for seed in 0..20_000 {
        let noise = noise(seed, 1500);
        let mut u = Unstructured::new(&noise);
        let value = ScVal::arbitrary(&mut u).unwrap();
        let other = ContractEvent::arbitrary(&mut u).unwrap();
        let ContractEventBody::V0(body) = &other.body;
        let fine = possible(&value) && possible(&body.data) && body.topics.iter().all(possible);
        let shown = format!("{value:?} {other:?}");
        let found = lock(&outcome(value, &[other, good()]), 1, &ESCROW);
        assert_eq!(found.is_ok(), fine, "{shown}");
        if fine { good_ones += 1 } else { bad_ones += 1 }
    }
    println!("{good_ones} read, {bad_ones} refused");
    assert!(good_ones > 1000 && bad_ones > 1000);
}

/// One changed byte: refused, or read like Stellar reads it.
#[test]
fn never_reads_something_else_than_stellar() {
    let bytes = outcome(
        units(1),
        &[event([1; 32], &[symbol("transfer")], units(5)), good()],
    );
    for at in 0..bytes.len() {
        for value in 0..=255 {
            let mut changed = bytes.clone();
            changed[at] = value;
            let Ok(found) = lock(&changed, 1, &ESCROW) else {
                continue;
            };
            let theirs =
                InvokeHostFunctionSuccessPreImage::from_xdr(&changed, Limits::none()).unwrap();
            let Lock {
                id,
                recipient,
                units: amount,
            } = found;
            let fields = data(&[
                ("id", self::bytes(&id)),
                ("recipient", self::bytes(&recipient)),
                ("units", units(amount)),
            ]);
            assert_eq!(theirs.events[1], event(ESCROW, &[symbol("locked")], fields));
        }
    }
}
