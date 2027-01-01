//! What has to be read of Stellar to believe one event without believing anybody.
//!
//! A validator signs an externalize statement for ledger N+1. Its value names the hash of the transaction set, whose
//! first field is the hash of header N. That header has the hash of all results, the results have the hash of what our
//! transaction returned, and in there is the event.
//!
//! Every byte comes from a stranger. Nothing here recurses, and every length is checked before it is used, because the
//! guest wraps on overflow. A part that the protocol of today does not know is refused, never skipped: what follows it
//! could be read at the wrong place, and accounts, assets and event data are bytes that an attacker chooses.
#![cfg_attr(not(test), no_std)]

pub mod event;
pub mod hash;
pub mod header;
pub mod results;
pub mod statement;
pub mod xdr;

pub type Bytes32 = [u8; 32];

/// The bytes are not what they are said to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

pub type Result<T> = core::result::Result<T, Malformed>;
