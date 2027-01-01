//! What the gateway stores, refuses and announces.

pub use shared::{Attestation, FeePlan, Fees, Quorum, SourceEvent, Transfer};
use soroban_sdk::{
    Address, BytesN, Env, Vec, contractclient, contracterror, contractevent, contracttype,
};

/// Numbered from 400, apart from the other contracts.
#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    BadConfig = 400,
    /// A watcher stopped this direction, see `stops`.
    Stopped = 401,
    /// Nothing is left after the fee, or the vault would not pay so little.
    AmountTooSmall = 402,
    AmountTooLarge = 403,
    /// One of the gateway's own contracts, one that does not exist, or an address that the vault cannot pay.
    BadRecipient = 404,
    AlreadyRequested = 405,
    NothingToDo = 406,
    NotAWatcher = 407,
    /// The same watcher stopped withdrawals less than `stop_pause` ago.
    StoppedRecently = 408,
    /// The fee is more than the owner allowed.
    FeeTooHigh = 409,
    /// A smallest fee of zero, or above the ceiling.
    BadFees = 410,
    /// Only an account can be shared by customers who are told apart by a memo.
    MemoNotAllowed = 411,
}

/// Fixed for good, except the watchers. Amounts are units of the token, times are seconds of the ledger.
#[contracttype]
#[derive(Clone)]
pub struct Config {
    /// Of the vault: its network, its address and the asset it holds, as attestations name them.
    pub network: BytesN<32>,
    pub vault: BytesN<32>,
    pub asset: BytesN<32>,
    /// The highest address that exists there.
    pub last_address: BytesN<32>,

    pub token: Address,
    pub issuer: Address,
    /// Guardian registries with the operators' keys and with the co-signers'.
    pub operators: Address,
    pub cosigners: Address,
    /// Receives the fees, as tokens, when somebody calls `collect`.
    pub treasury: Address,
    /// Ends stops and names the watchers.
    pub council: Address,
    /// Each of them can stop credits, and withdrawals for a while.
    pub watchers: Vec<Address>,

    /// Smallest and largest payout of the vault.
    pub minimum: i128,
    pub maximum: i128,
    /// Fee in either direction: this many millionths of the amount, but at least what `fees` says.
    pub fee_ppm: i128,
    /// No smallest fee can ever be above this. Every deposit is worth more, so that a fee can never eat one.
    pub fee_ceiling: i128,
    /// Time between announcing a higher smallest fee and charging it.
    pub fee_delay: u64,

    /// How long a watcher stops withdrawals, and how long the same one has to wait before doing it again, counted from
    /// the last time.
    pub stop_length: u64,
    pub stop_pause: u64,
}

/// The issuer's interface, see `issuer`.
#[contractclient(name = "IssuerClient")]
pub trait IssuerInterface {
    fn mint(env: Env, key: BytesN<32>, payments: Vec<(Address, i128)>);
    fn burn(env: Env, amount: i128);
    fn used(env: Env, key: BytesN<32>) -> bool;
}

/// Somebody the vault owes coins. The tokens are burned.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    pub owner: Address,
    /// What the vault pays.
    pub units: i128,
    pub fee: i128,
    pub recipient: BytesN<32>,
    pub at: u64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stops {
    /// No credits until the council resumes them.
    pub credits: bool,
    /// No withdrawals before this time.
    pub withdrawals_until: u64,
    /// When each watcher last stopped withdrawals, in the order of the settings.
    pub last: Vec<u64>,
}

#[contracttype]
pub enum Key {
    Config,
    Stops,
    Fees,
    Withdrawal(BytesN<32>),
}

#[contractevent(topics = ["credited"])]
pub struct Credited {
    #[topic]
    pub to: Address,
    pub id: BytesN<32>,
    pub memo: Option<u64>,
    pub units: i128,
    pub fee: i128,
}

/// Guardians act on this and on the record of the withdrawal.
#[contractevent(topics = ["withdrawn"])]
pub struct Withdrawn {
    #[topic]
    pub owner: Address,
    pub id: BytesN<32>,
}

#[contractevent(topics = ["fees_set"])]
pub struct FeesSet {
    pub current: Fees,
    pub next: Fees,
    pub from: u64,
}
