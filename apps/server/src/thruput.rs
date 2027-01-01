//! XLM on Thruput. What is locked in the escrow on Stellar is proven there without us (`thruput/relay`), and we only
//! watch it. For a burn there, guardians sign and we send the release. No transfers, webhooks or refunds belong to it.

use serde::{Deserialize, Serialize};
use toketoke_attestation::Word;
use toketoke_chains::thruput::Route;

use crate::routes::{Current, FeePlan, word};

pub mod api;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod relay;
pub mod work;

/// Also the name of its last reading in `snapshots`.
pub(crate) const JOB: &str = "thruput";

/// What is used of `thruput` in the deployment file. Rules are units, written as text.
#[derive(Debug, Clone, Deserialize)]
pub struct Deployment {
    /// 32 bytes in hex: the hash of the network, and our contract there.
    pub network: String,
    pub bridge: String,
    /// As Thruput writes addresses.
    pub bridge_address: String,
    pub client_address: String,
    pub contracts: Contracts,
    pub start: Start,
    pub rules: Rules,
}

/// On Stellar.
#[derive(Debug, Clone, Deserialize)]
pub struct Contracts {
    pub escrow: String,
    pub token: String,
    pub operators: String,
    pub cosigners: String,
}

/// The ledger of Stellar before which there is nothing.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Start {
    pub stellar: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rules {
    pub minimum: String,
    pub maximum: String,
    pub burst: String,
    pub per_day: String,
    pub ceiling: String,
    pub fee_ppm: String,
}

impl Deployment {
    pub fn route(&self, stellar: Word) -> anyhow::Result<Route> {
        Ok(Route {
            stellar,
            network: word(&self.network)?,
            bridge: word(&self.bridge)?,
        })
    }
}

/// The last reading. Amounts are units.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub bridge: Bridge,
    pub escrow: Escrow,
    pub operators: Current,
    pub cosigners: Current,
}

/// Our contract on Thruput.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Bridge {
    pub height: u64,
    pub supply: u64,
    /// The most that one lock could be paid with.
    pub available: u64,
    pub burns: u64,
}

/// The contract on Stellar.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Escrow {
    pub ledger: u64,
    pub locked: u64,
    /// The most that could be released.
    pub available: u64,
    pub locks_stopped: bool,
    /// Unix time.
    pub releases_until: u64,
    pub fees: FeePlan,
}

#[derive(Debug, Clone)]
pub struct Lock {
    pub owner: String,
    pub recipient: Word,
    pub units: u64,
    pub fee: u64,
    pub at: u64,
}

#[derive(Debug, Clone)]
pub struct Burn {
    pub owner: Word,
    pub recipient: String,
    pub units: u64,
    pub at: u64,
}

/// Something the escrow did, with its transaction.
#[derive(Debug, Clone)]
pub enum Event {
    Locked { id: Word, tx: Word },
    Released { id: Word, fee: u64, tx: Word },
}
