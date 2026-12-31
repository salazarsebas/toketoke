//! What the operator of a guardian accepts. None of it is read from the contracts or the server. The defaults are the
//! published values of the test network.

use serde::{Deserialize, Serialize};
use toketoke_chains::btc::bitcoin::{Transaction, constants::COINBASE_MATURITY};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// Depth of a deposit before it is attested, and of a coin before a payout spends it.
    pub confirmations: u32,
    /// Oldest deposit that is credited or used for a payout, in blocks.
    pub fresh: u32,
    /// Age at which a depositor takes a deposit back. Part of every deposit address.
    pub refund_after: u32,
    /// Age at which the recovery holders can move a coin. Part of every vault address.
    pub recover_after: u32,
    pub operator_quorum: u32,
    pub cosigner_quorum: u32,
    /// Smallest deposit, in satoshis.
    pub min_sats: u64,
    /// Largest single deposit or payout.
    pub max_transfer_sats: u64,
    /// Most that one key attests within a day.
    pub max_day_sats: u64,
    /// Most that one key signs out within `payout_window` seconds.
    pub max_window_sats: u64,
    pub payout_window: u64,
    /// Payouts from this size wait `large_delay` seconds after the request.
    pub large_sats: u64,
    pub large_delay: u64,
    /// Fee the bridge may keep of a withdrawal: millionths, and at least `fee_min_units` of the token.
    pub fee_ppm: i64,
    pub fee_min_units: i64,
}

impl Policy {
    /// Confirmations before an output of this transaction counts. Bitcoin lets nobody spend a block reward earlier, and
    /// a payout that needs one would wait.
    pub fn needed(&self, tx: &Transaction) -> u32 {
        match tx.is_coinbase() {
            true => self.confirmations.max(COINBASE_MATURITY),
            false => self.confirmations,
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            confirmations: 3,
            fresh: 1_008,
            refund_after: 4_320,
            recover_after: 26_280,
            operator_quorum: 5,
            cosigner_quorum: 2,
            min_sats: 5_000,
            max_transfer_sats: 300_000_000,
            // The issuer's limit for a day and one burst.
            max_day_sats: 2_800_000_000,
            // One burst and what refills while it lasts.
            max_window_sats: 600_000_000,
            payout_window: 10_368,
            large_sats: 100_000_000,
            large_delay: 6 * 3_600,
            fee_ppm: 1_000,
            fee_min_units: 50,
        }
    }
}
