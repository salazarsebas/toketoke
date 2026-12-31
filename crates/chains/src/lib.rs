//! Access to both chains for the toketoke server and guardian.
//!
//! * [`stellar`] sends contract calls so that each takes effect once, and reads ledger entries and events.
//! * [`bridge`] is the typed view of what the contracts store.
//! * [`btc`] reads Bitcoin from an Esplora server or a node, builds proofs and finishes payouts.

pub mod bridge;
pub mod btc;
mod patience;
pub mod scval;
pub mod stellar;

/// Why a request got no answer, for the log. Without the address, because some providers put a key into it.
pub fn reason(error: reqwest::Error) -> String {
    let error = error.without_url();
    let first = std::error::Error::source(&error);
    // The error itself only says that something went wrong while sending. The last cause says what.
    match std::iter::successors(first, |e| e.source()).last() {
        Some(cause) => format!("{error}: {cause}"),
        None => error.to_string(),
    }
}
