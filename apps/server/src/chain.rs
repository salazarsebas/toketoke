//! What the server needs from Bitcoin and Stellar, and nothing about how it is done. `crates/chains` implements
//! this, tests use the stand-in in `fake`.

use std::sync::Arc;

use async_trait::async_trait;

use toketoke_attestation::Word;

use crate::routes::{Current, FeePlan, Route};
use crate::thruput;

#[cfg(any(test, feature = "fake"))]
pub mod fake;

pub type Result<T> = std::result::Result<T, ChainError>;

#[derive(Debug, Clone)]
pub enum ChainError {
    /// The chain could not be asked. Try again later.
    Unreachable(String),
    /// The chain answered and said no.
    Refused(String),
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(e) => write!(f, "chain unreachable: {e}"),
            Self::Refused(e) => write!(f, "refused by the chain: {e}"),
        }
    }
}

impl std::error::Error for ChainError {}

pub type Txid = [u8; 32];

/// The bridge as it stands at one ledger. Amounts are satoshis, times are unix seconds.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Bridge {
    pub ledger: u64,
    pub ledger_time: u64,
    pub bridge_contract: String,
    pub bitcoin_client_contract: String,
    pub guardian_registry_contract: String,
    pub issuer_contract: String,
    pub token_contract: String,
    /// `CODE:ISSUER` of the classic asset.
    pub token_asset: String,
    pub guardian_set: u32,
    pub vault_version: u32,
    pub guardian_threshold: u32,
    pub members: Vec<Member>,
    /// Present while a watcher's stop holds.
    pub credits_stop: Option<Stop>,
    pub payouts_stop: Option<Stop>,
    pub issue_available_sats: u64,
    pub issue_total_remaining_sats: u64,
    pub payout_available_sats: u64,
    pub minimum_sats: u64,
    /// What a payout leaves in the vault is nothing or at least this.
    #[serde(default)]
    pub smallest_coin_sats: u64,
    pub maximum_deposit_sats: u64,
    pub maximum_payout_sats: u64,
    pub large_payout_sats: u64,
    pub large_payout_wait_seconds: u64,
    pub fee_floor_sats: u64,
    pub fee_basis_points: u32,
    pub confirmations: u32,
    /// Blocks after which a depositor can take an uncredited deposit back.
    pub refund_blocks: u32,
    pub issued_sats: u64,
    /// Addresses that hold the reserve besides unswept deposit addresses.
    pub vault_addresses: Vec<String>,
    /// Best block the light client on Stellar knows.
    pub light_height: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Stop {
    pub by: Option<String>,
    pub since: Option<u64>,
    /// None for a stop that only the council ends.
    pub until: Option<u64>,
}

/// An operator or a co-signer.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Member {
    /// What the deployment calls it.
    #[serde(default)]
    pub name: Option<String>,
    pub cosigner: bool,
    /// Its Stellar address, as the bridge lists its watchers.
    pub account: String,
    /// Public key in the vault script, hex.
    pub vault_key: Option<String>,
    /// Public key it attests deposits with, hex. Operators only.
    pub attestation_key: Option<String>,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Tip {
    pub height: u64,
    pub time: u64,
}

/// The Bitcoin wallet that pays for payouts to be mined, as last counted.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FeeWallet {
    pub address: String,
    /// In mined blocks.
    pub sats: u64,
    /// What it takes to pay for one payout.
    pub needed_sats: u64,
}

impl FeeWallet {
    pub fn missing(&self) -> u64 {
        self.needed_sats.saturating_sub(self.sats)
    }
}

/// How the fee wallet is set up.
#[derive(Debug, Clone)]
pub struct Wallet {
    pub address: String,
    pub needed_sats: u64,
    /// Satoshis per virtual byte: of the first child, and the most a later one may offer.
    pub rate: u64,
    pub rate_max: u64,
}

/// An unspent output that is ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coin {
    pub txid: Txid,
    pub vout: u32,
    pub sats: u64,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub hash: [u8; 32],
    pub prev: [u8; 32],
    pub txs: Vec<BlockTx>,
}

#[derive(Debug, Clone)]
pub struct BlockTx {
    pub txid: Txid,
    pub spends: Vec<(Txid, u32)>,
    /// Script and satoshis.
    pub outputs: Vec<(Vec<u8>, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Built {
    /// The payout, the child that pays for it, and the fee coins the child spends.
    Package {
        parent: Vec<u8>,
        child: Vec<u8>,
        spends: Vec<(Txid, u32)>,
    },
    /// Not enough signatures yet.
    Unsigned,
    /// Signed, but these coins lack this much.
    Unfunded { missing_sats: u64 },
}

/// A deposit script: the address and what the bridge needs to build it again.
#[derive(Debug, Clone)]
pub struct DepositScript {
    pub address: String,
    pub version: u32,
    pub refund: Vec<u8>,
    pub witness_script: Vec<u8>,
    pub script_pubkey: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms {
    pub version: u32,
    pub to: String,
    pub salt: u32,
    pub refund: Vec<u8>,
}

/// An output that pays an address.
#[derive(Debug, Clone)]
pub struct Output {
    pub txid: Txid,
    pub vout: u32,
    pub sats: u64,
    /// None while in the mempool.
    pub height: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Deposit {
    pub txid: Txid,
    pub vout: u32,
    pub sats: u64,
    pub terms: Terms,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepositState {
    Open,
    Credited,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Requested,
    Approved,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Withdrawal {
    pub owner: String,
    /// What the recipient gets, and the fee kept.
    pub sats: u64,
    pub fee_sats: u64,
    pub recipient: String,
    pub stage: Stage,
    /// The recorded payout transaction once approved.
    pub order: Option<Txid>,
    /// Ledger time of the request.
    pub requested_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderState {
    Open,
    Done,
    Lost,
}

/// Something the bridge did, read from its events.
#[derive(Debug, Clone)]
pub enum Event {
    /// A watcher stopped a direction. `deposits` says which one.
    Stopped {
        deposits: bool,
        by: String,
        until: Option<u64>,
        ledger: u32,
        /// Unix time of the ledger, when the RPC still knows it.
        at: Option<u64>,
        tx: [u8; 32],
    },
    Resumed {
        deposits: bool,
        ledger: u32,
        tx: [u8; 32],
    },
    Requested {
        id: [u8; 32],
        tx: [u8; 32],
    },
    /// A payout was recorded. The ids are withdrawals, or deposits that are sent back.
    Approved {
        ids: Vec<[u8; 32]>,
        order: Txid,
        tx: [u8; 32],
    },
    Cancelled {
        id: [u8; 32],
        tx: [u8; 32],
    },
    Credited {
        txid: Txid,
        vout: u32,
        tx: [u8; 32],
    },
    Settled {
        order: Txid,
        tx: [u8; 32],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountState {
    pub exists: bool,
    pub trusts_token: bool,
}

/// A contract call the worker wants made.
#[derive(Debug, Clone)]
pub enum Call {
    /// The next block headers for the light client, if it lags.
    Headers,
    Credit {
        deposit: Deposit,
        guardian_set: u32,
        expiry: u64,
        signatures: Vec<(Vec<u8>, Vec<u8>)>,
    },
    /// `deposits` are unswept deposit coins that may pay, next to the vault's own.
    Approve {
        withdrawals: Vec<[u8; 32]>,
        /// What may be spent, the largest first.
        coins: Vec<Coin>,
    },
    Settle {
        order: Txid,
    },
    Relocate {
        deposits: Vec<Deposit>,
    },
    /// Has the gateway of a route create the tokens of a deposit.
    RouteCredit {
        gateway: String,
        id: [u8; 32],
        to: String,
        /// Whose the coins are, if `to` is shared.
        memo: Option<u64>,
        units: u64,
        operators: Attestation,
        cosigners: Attestation,
    },
    /// Has the escrow pay for a burn on Thruput.
    Release {
        escrow: String,
        id: [u8; 32],
        to: String,
        units: u64,
        operators: Attestation,
        cosigners: Attestation,
    },
}

/// A quorum of one group of guardians: signatures with the position of their key in the registry's set.
#[derive(Debug, Clone)]
pub struct Attestation {
    pub guardian_set: u32,
    pub expiry: u64,
    pub signatures: Vec<(u32, [u8; 64])>,
}

/// One version of the guardian set of a registry.
#[derive(Debug, Clone)]
pub struct GuardianSet {
    pub keys: Vec<[u8; 32]>,
    pub threshold: u32,
    /// Bit i set means `keys[i]` no longer counts.
    pub revoked: u32,
}

/// Something a gateway did, read from its events, with the Stellar transaction it happened in.
#[derive(Debug, Clone)]
pub enum GatewayEvent {
    Credited {
        id: [u8; 32],
        /// What the gateway kept, in units.
        fee: u64,
        tx: [u8; 32],
    },
    Withdrawn {
        id: [u8; 32],
        tx: [u8; 32],
    },
}

/// Tokens a gateway burned. Amounts are units.
#[derive(Debug, Clone)]
pub struct Burned {
    pub owner: String,
    /// What the vault pays.
    pub units: u64,
    pub fee: u64,
    pub recipient: [u8; 32],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Stops {
    pub credits: bool,
    /// Unix time.
    pub withdrawals_until: u64,
}

/// What the issuer of a route's token has created, may create now and may still ever create, in units.
#[derive(Debug, Clone, Copy)]
pub struct Issuer {
    /// The ledger of Stellar it was read in.
    pub ledger: u64,
    pub issued: u64,
    pub available: u64,
    pub remaining: u64,
}

/// The contracts on Stellar that belong to the routes.
#[async_trait]
pub trait Gateways: Send + Sync {
    /// The routes of the deployment whose networks can be reached.
    fn routes(&self) -> &[Arc<Route>] {
        &[]
    }
    /// Events after `cursor`, oldest first, and the cursor to pass next time.
    async fn gateway_events(
        &self,
        gateway: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<GatewayEvent>, String)>;
    async fn gateway_credited(&self, gateway: &str, id: &[u8; 32]) -> Result<bool>;
    async fn gateway_withdrawal(&self, gateway: &str, id: &[u8; 32]) -> Result<Option<Burned>>;
    async fn gateway_stops(&self, gateway: &str) -> Result<Stops>;
    /// The smallest fees now, and what was announced.
    async fn gateway_fees(&self, gateway: &str) -> Result<FeePlan>;
    /// A rotation shows up within a minute.
    async fn current_set(&self, registry: &str) -> Result<Current>;
    /// Refused if the registry has no such version.
    async fn guardian_set(&self, registry: &str, version: u32) -> Result<GuardianSet>;
    async fn issuer(&self, issuer: &str) -> Result<Issuer>;
    /// Whether an account can receive `asset`, written `CODE:ISSUER`.
    async fn holder(&self, address: &str, asset: &str) -> Result<AccountState>;
}

/// The escrow and our contract on Thruput. None of these is asked when `thruput` is None.
#[async_trait]
pub trait Thruput: Send + Sync {
    /// The deployment, if this server was given one and a server of Thruput.
    fn thruput(&self) -> Option<&thruput::Deployment>;
    /// The id of the Stellar network, as attestations name it.
    fn stellar_network(&self) -> Word;
    /// The server of Thruput serves the right network, and both contracts belong to each other.
    async fn thruput_checked(&self) -> Result<()>;
    async fn thruput_bridge(&self) -> Result<thruput::Bridge>;
    async fn thruput_escrow(&self) -> Result<thruput::Escrow>;
    /// Events after `cursor`, oldest first, and the cursor to pass next time.
    async fn thruput_events(&self, cursor: Option<&str>) -> Result<(Vec<thruput::Event>, String)>;
    async fn thruput_lock(&self, id: &Word) -> Result<Option<thruput::Lock>>;
    /// Whether the tokens of a lock were made.
    async fn thruput_paid(&self, lock: &Word) -> Result<bool>;
    async fn thruput_burned(&self, number: u64) -> Result<Option<thruput::Burn>>;
    /// Whether the escrow paid for the burn with this id.
    async fn thruput_released(&self, id: &Word) -> Result<bool>;
}

/// Signed and not sent. Times are the chain's own.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub hash: [u8; 32],
    pub envelope: Vec<u8>,
    pub built_at: u64,
    pub valid_until: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Applied,
    Failed,
    /// May still land.
    Open,
    /// Provably never will.
    Dead,
}

#[async_trait]
pub trait Chains: Gateways + Thruput {
    async fn bridge(&self) -> Result<Bridge>;
    async fn bitcoin_tip(&self) -> Result<Tip>;

    /// `refund_address` is a P2WPKH address. Refused if it is none.
    async fn deposit_script(
        &self,
        to: &str,
        salt: u32,
        refund_address: &str,
    ) -> Result<DepositScript>;
    /// The output script of an address a payout can go to, None for anything else.
    fn output_script(&self, address: &str) -> Option<Vec<u8>>;
    fn valid_stellar_address(&self, address: &str) -> bool;
    /// SHA-256 of the owner as XDR `ScVal`, then the salt: the bridge's id of a withdrawal.
    fn withdrawal_id(&self, owner: &str, salt: &[u8; 32]) -> Result<[u8; 32]>;
    /// Names and base64 XDR values of `bridge.request(owner, salt, units, script)`.
    fn request_arguments(
        &self,
        owner: &str,
        salt: &[u8; 32],
        units: i128,
        script: &[u8],
    ) -> Result<Vec<(String, String)>>;
    /// Whether a mined transaction is the reward of its block.
    async fn is_coinbase(&self, txid: &Txid) -> Result<bool>;
    /// The unspent outputs that pay the address.
    async fn outputs(&self, address: &str) -> Result<Vec<Output>>;
    /// Where an empty database starts reading blocks: the light client's checkpoint.
    fn scan_start(&self) -> Option<u64>;
    /// None above the tip.
    async fn block_hash(&self, height: u64) -> Result<Option<[u8; 32]>>;
    async fn block(&self, height: u64) -> Result<Option<Block>>;
    /// Confirmations of a Bitcoin transaction. None if the node does not know it, 0 in the mempool.
    async fn bitcoin_confirmations(&self, txid: &Txid) -> Result<Option<u64>>;
    /// Whether a Stellar transaction succeeded. None if the RPC does not know it.
    async fn stellar_transaction(&self, hash: &[u8; 32]) -> Result<Option<bool>>;
    async fn account(&self, address: &str) -> Result<AccountState>;

    async fn deposit_state(&self, txid: &Txid, vout: u32) -> Result<DepositState>;
    async fn withdrawal(&self, id: &[u8; 32]) -> Result<Option<Withdrawal>>;
    async fn order_state(&self, order: &Txid) -> Result<Option<OrderState>>;
    /// Events after `cursor`, oldest first, and the cursor to pass next time.
    async fn events(&self, cursor: Option<&str>) -> Result<(Vec<Event>, String)>;

    /// Whether `signature` is `key`'s attestation of this deposit and `key` is a guardian of that set.
    async fn check_attestation(
        &self,
        deposit: &Deposit,
        guardian_set: u32,
        expiry: u64,
        key: &[u8],
        signature: &[u8],
    ) -> Result<bool>;
    /// The outputs a recorded order spends.
    async fn order_inputs(&self, order: &Txid) -> Result<Vec<(Txid, u32)>>;
    /// Whether `signatures` are `key`'s, one per input of the recorded order, and `key` belongs to the vault.
    /// `deposits` are the inputs that are deposit coins, whose scripts follow from their terms.
    async fn check_payout_signatures(
        &self,
        order: &Txid,
        key: &[u8],
        signatures: &[Vec<u8>],
    ) -> Result<bool>;
    /// Sends the payout with the child that pays the miner, if the signatures are enough. False if they are not.
    /// The finished payout with a child paying `rate` from `fees`. Nothing is sent.
    async fn build_payout(
        &self,
        order: &Txid,
        signatures: &[(Vec<u8>, Vec<Vec<u8>>)],
        fees: &[Coin],
        rate: u64,
    ) -> Result<Built>;
    async fn send_package(&self, parent: &[u8], child: &[u8]) -> Result<()>;

    /// The account that submits our calls.
    /// Unix time of the ledger a transaction is in.
    async fn stellar_time(&self, hash: &[u8; 32]) -> Result<Option<u64>>;
    /// Which of these signatures the mined payout carries in its witness, and the time of its block.
    async fn payout_signers(
        &self,
        order: &Txid,
        signatures: &[(Vec<u8>, Vec<Vec<u8>>)],
    ) -> Result<Option<(Vec<Vec<u8>>, u64)>>;
    fn wallet(&self) -> Wallet;
    /// False for a refund worth less than it costs us to get mined.
    async fn worth_paying(&self, order: &Txid) -> Result<bool>;
    fn relayer(&self) -> String;
    /// Builds and signs a call without sending it. None if there is nothing to do.
    async fn prepare(&self, call: &Call) -> Result<Option<Prepared>>;
    /// Looks the transaction up and sends the same bytes again while it can still land.
    async fn send(&self, tx: &Prepared) -> Result<Fate>;
    /// Looks the transaction up without sending anything.
    async fn look(&self, tx: &Prepared) -> Result<Fate>;
}
