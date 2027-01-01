//! Finds the lock of the escrow in what a transaction returned and announced.
//!
//! `InvokeHostFunctionSuccessPreImage` holds the return value and all events. Any contract of the transaction can put
//! any bytes into them, also bytes that look like our event. So everything is read from the start, and an event counts
//! only where the list has one.

use crate::xdr::{Reader, demand};
use crate::{Bytes32, Malformed, Result};

/// `ContractEvent` of type contract.
const CONTRACT: u32 = 1;

/// SCVal types, as `SCValType` numbers them.
const I128: u32 = 10;
const BYTES: u32 = 13;
const SYMBOL: u32 = 15;
const MAP: u32 = 17;
/// The name of a program that another contract manages (CAP-85).
const EXECUTABLE_TAG: u32 = 22;

/// What the escrow took in, and for whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock {
    pub id: Bytes32,
    pub recipient: Bytes32,
    pub units: i128,
}

/// The event at `index` of the list, if the escrow made it. The whole list has to be well formed.
pub fn lock(outcome: &[u8], index: u32, escrow: &Bytes32) -> Result<Lock> {
    let mut r = Reader::new(outcome);
    skip_value(&mut r)?;
    let count = r.count()?;
    let mut found = None;
    for at in 0..count {
        let (contract, body) = event(&mut r)?;
        if at == index {
            demand(contract == Some(escrow))?;
            found = Some(read_lock(body)?);
        }
    }
    r.end()?;
    found.ok_or(Malformed)
}

/// Reads one event. Gives the contract that made it, if it is one of type contract, and its topics and data.
fn event<'a>(r: &mut Reader<'a>) -> Result<(Option<&'a Bytes32>, Reader<'a>)> {
    r.exactly(0)?;
    let contract = if r.flag()? { Some(r.hash()?) } else { None };
    let kind = r.u32()?;
    demand(kind <= 2)?;
    r.exactly(0)?;
    let body = r.clone();
    let topics = r.count()?;
    for _ in 0..topics {
        skip_value(r)?;
    }
    skip_value(r)?;
    Ok((contract.filter(|_| kind == CONTRACT), body))
}

/// Topics `["locked"]`, data `{ id, recipient, units }`. Another order or another field is another event.
fn read_lock(mut r: Reader) -> Result<Lock> {
    r.exactly(1)?;
    symbol(&mut r, b"locked")?;
    r.exactly(MAP)?;
    r.exactly(1)?; // there is a map
    r.exactly(3)?;
    symbol(&mut r, b"id")?;
    let id = bytes32(&mut r)?;
    symbol(&mut r, b"recipient")?;
    let recipient = bytes32(&mut r)?;
    symbol(&mut r, b"units")?;
    r.exactly(I128)?;
    let units = r.i128()?;
    Ok(Lock {
        id,
        recipient,
        units,
    })
}

fn symbol(r: &mut Reader, name: &[u8]) -> Result<()> {
    r.exactly(SYMBOL)?;
    demand(r.opaque(32)? == name)
}

fn bytes32(r: &mut Reader) -> Result<Bytes32> {
    r.exactly(BYTES)?;
    r.opaque(32)?.try_into().map_err(|_| Malformed)
}

/// Reads any value that a contract can return or announce. Lists only add to how many values are still to come, so a
/// value inside of a value inside of a value costs no stack.
fn skip_value(r: &mut Reader) -> Result<()> {
    let mut left: u32 = 1;
    while left > 0 {
        left -= 1;
        match r.u32()? {
            0 => drop(r.flag()?),
            1 => {}
            // An error has a type, then a code that is free only for errors of contracts.
            2 => {
                let kind = r.u32()?;
                let code = r.u32()?;
                demand(kind <= 9 && (kind == 0 || code <= 9))?;
            }
            3 | 4 => drop(r.take(4)?),
            5..=8 => drop(r.take(8)?),
            9 | I128 => drop(r.take(16)?),
            11 | 12 => drop(r.take(32)?),
            BYTES | 14 | EXECUTABLE_TAG => drop(r.opaque(usize::MAX)?),
            SYMBOL => drop(r.opaque(32)?),
            16 => {
                r.exactly(1)?;
                left = left.checked_add(r.count()?).ok_or(Malformed)?;
            }
            MAP => {
                r.exactly(1)?;
                let values = r.count()?.checked_mul(2).ok_or(Malformed)?;
                left = left.checked_add(values).ok_or(Malformed)?;
            }
            18 => address(r)?,
            // The rest are keys of the ledger, which a contract never sees.
            _ => return Err(Malformed),
        }
    }
    Ok(())
}

fn address(r: &mut Reader) -> Result<()> {
    match r.u32()? {
        0 | 3 => drop(r.account()?), // a claimable balance has the shape of an account
        1 | 4 => drop(r.hash()?),
        2 | 5 => drop(r.take(40)?),
        _ => return Err(Malformed),
    }
    Ok(())
}
