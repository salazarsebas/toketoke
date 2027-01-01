//! What a validator signs when a ledger is decided.

use crate::xdr::{Reader, demand};
use crate::{Bytes32, Malformed, Result};

const EXTERNALIZE: u32 = 2;
/// `ENVELOPE_TYPE_SCP`, so that no signature over something else passes for one over a statement.
const SIGNED_AS: u32 = 1;
/// A statement has about 250 bytes. Longer ones only have upgrades in them, at most six of 128 bytes.
pub const LONGEST: usize = 1280;

/// `SCPEnvelope`, not verified.
pub struct Envelope<'a> {
    pub validator: &'a Bytes32,
    pub signature: &'a [u8; 64],
    pub decided: Decided,
    statement: &'a [u8],
}

/// What the statement says happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decided {
    pub sequence: u32,
    /// The close time, in seconds since 1970.
    pub closed: u64,
    pub before: Before,
}

/// How a decided value names the ledger before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// By the hash of a transaction set, which names it.
    Set(Bytes32),
    /// Directly, where the validators dropped the set (CAP-83).
    Header(Bytes32),
}

impl<'a> Envelope<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let validator = r.account()?;
        let sequence = u32::try_from(r.u64()?).map_err(|_| Malformed)?;
        r.exactly(EXTERNALIZE)?;
        r.u32()?; // the ballot's number
        let mut value = Reader::new(r.opaque(LONGEST)?);
        let (closed, before) = read_value(&mut value)?;
        value.end()?;
        r.u32()?; // the highest ballot
        r.hash()?; // the quorum set
        r.exactly(64)?;
        let signature = r.array()?;
        r.end()?;
        // The signature is the last 68 bytes, with its length.
        let statement = &bytes[..bytes.len() - 68];
        demand(statement.len() <= LONGEST)?;
        Ok(Self {
            validator,
            signature,
            decided: Decided {
                sequence,
                closed,
                before,
            },
            statement,
        })
    }

    /// Writes what the validator signed to the front of `buffer`.
    pub fn message<'b>(&self, network: &Bytes32, buffer: &'b mut [u8; LONGEST + 36]) -> &'b [u8] {
        let end = 36 + self.statement.len();
        buffer[..32].copy_from_slice(network);
        buffer[32..36].copy_from_slice(&SIGNED_AS.to_be_bytes());
        buffer[36..end].copy_from_slice(self.statement);
        &buffer[..end]
    }
}

/// `StellarValue`, in a statement and in a header. Gives its close time too.
pub fn read_value(r: &mut Reader) -> Result<(u64, Before)> {
    let set = *r.hash()?;
    let closed = r.u64()?;
    let upgrades = r.count()?;
    demand(upgrades <= 6)?;
    for _ in 0..upgrades {
        r.opaque(128)?;
    }
    let kind = r.u32()?;
    if kind == 3 || kind == 4 {
        r.u64()?; // the close time in milliseconds
    }
    let before = match kind {
        1 | 3 => Before::Set(set),
        2 | 4 => {
            demand(set == [0; 32])?;
            r.hash()?; // the set that was dropped
            let header = *r.hash()?;
            r.u32()?; // the version of that ledger
            Before::Header(header)
        }
        _ => return Err(Malformed),
    };
    r.account()?;
    demand(r.opaque(64)?.len() == 64)?;
    Ok((closed, before))
}
