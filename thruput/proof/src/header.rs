//! The parts of a ledger header and of a transaction set that lead on.

use crate::statement::read_value;
use crate::xdr::Reader;
use crate::{Bytes32, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub sequence: u32,
    /// Hash of the header before.
    pub previous: Bytes32,
    /// Hash of the results of all its transactions.
    pub results: Bytes32,
}

impl Header {
    /// Reads up to the sequence only. Whoever calls this knows the hash of a header that consensus made, so the rest is
    /// what it should be, and a field that a later protocol adds at the end does no harm.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        r.u32()?; // the protocol
        let previous = *r.hash()?;
        read_value(&mut r)?;
        let results = *r.hash()?;
        r.hash()?; // the state
        let sequence = r.u32()?;
        Ok(Self {
            sequence,
            previous,
            results,
        })
    }
}

/// The ledger that a `GeneralizedTransactionSet` was made for. Only its start is needed here.
pub fn made_for(set: &[u8]) -> Result<&Bytes32> {
    let mut r = Reader::new(set);
    r.exactly(1)?;
    r.hash()
}
