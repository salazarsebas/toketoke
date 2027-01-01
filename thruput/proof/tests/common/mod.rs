//! Bytes that Stellar's testnet made (`builder/test/record.ts` fetched them), and bytes that nobody made.
#![allow(dead_code)]

use sha2::{Digest, Sha256};
use toketoke_stellar_proof::Bytes32;

pub struct Recorded {
    pub header: &'static [u8],
    pub statements: [&'static [u8]; 3],
    pub set: &'static [u8],
    pub results: &'static [u8],
}

macro_rules! recorded {
    ($name:literal) => {
        Recorded {
            header: include_bytes!(concat!("../../../fixtures/", $name, "/header.xdr")),
            statements: [
                include_bytes!(concat!("../../../fixtures/", $name, "/statement-0.xdr")),
                include_bytes!(concat!("../../../fixtures/", $name, "/statement-1.xdr")),
                include_bytes!(concat!("../../../fixtures/", $name, "/statement-2.xdr")),
            ],
            set: include_bytes!(concat!("../../../fixtures/", $name, "/set.xdr")),
            results: include_bytes!(concat!("../../../fixtures/", $name, "/results.xdr")),
        }
    };
}

/// A ledger with a contract call in it that made two events.
pub const REAL: Recorded = recorded!("real");
/// A ledger before a set of 105,944 bytes.
pub const LARGE: Recorded = recorded!("large");
pub const TRANSACTION: &Bytes32 = include_bytes!("../../../fixtures/real/transaction");
pub const OUTCOME: &[u8] = include_bytes!("../../../fixtures/real/outcome.xdr");

pub fn sha256(bytes: &[u8]) -> Bytes32 {
    Sha256::digest(bytes).into()
}

/// The same noise on every run.
pub fn noise(seed: u64, length: usize) -> Vec<u8> {
    let blocks = (0u64..).flat_map(|i| sha256(&[seed.to_be_bytes(), i.to_be_bytes()].concat()));
    blocks.take(length).collect()
}
