//! Sends a Stellar contract call so that it takes effect once, whatever the process, the network or the RPC server
//! does. The bytes are stored before they are sent, only the ledger says what happened, and a second transaction is
//! built only when the first one is provably dead.
//!
//! * [`rules`] decides. No input or output, so every case can be tested.
//! * [`rpc`] asks an RPC server.
//! * [`call`] turns a contract call into signed bytes.
//! * [`journal`] is where the bytes are stored before they are sent.
//! * [`read`] asks a contract a question.
//! * [`submit`] builds, signs and follows a transaction for a caller that stores it.
//! * [`sender`] ties them together, one short pass at a time, so that a job queue can drive it.

pub mod call;
pub mod journal;
pub mod read;
pub mod rpc;
pub mod rules;
pub mod sender;
pub mod submit;

pub use call::{Call, Key, Network};
pub use journal::{Journal, Memory};
pub use read::{call_of, read};
pub use rpc::{Http, Rpc};
pub use sender::{Outcome, Progress, Sender, Step};
pub use stellar_xdr as xdr;
