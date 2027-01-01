//! What the escrow stores, refuses and announces.

pub use shared::{Attestation, FeePlan, Fees, Quorum, SourceEvent, Transfer};
use soroban_sdk::{Address, BytesN, Vec, contracterror, contractevent, contracttype};

/// Numbered from 500, apart from the other contracts.
#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    BadConfig = 500,
    /// A watcher stopped this direction, see `stops`.
    Stopped = 501,
    /// Less than the minimum after the fee, or nothing at all.
    AmountTooSmall = 502,
    AmountTooLarge = 503,
    /// One of the escrow's own contracts, one that does not exist, or no address on Thruput.
    BadRecipient = 504,
    AlreadyLocked = 505,
    NothingToDo = 506,
    NotAWatcher = 507,
    /// The same watcher stopped releases less than `stop_pause` ago.
    StoppedRecently = 508,
    /// The fee is more than the owner allowed.
    FeeTooHigh = 509,
    /// A smallest fee of zero, or above the ceiling.
    BadFees = 510,
    /// This burn was paid already.
    AlreadyReleased = 511,
    /// More than the limit allows right now.
    TooFast = 512,
    /// More than is locked for Thruput.
    NotHeld = 513,
    /// More than the contract on Thruput could ever make.
    TooMuch = 514,
}

/// Fixed for good, except the watchers. Amounts are units of the asset, times are seconds of the ledger.
#[contracttype]
#[derive(Clone)]
pub struct Config {
    /// The hash of Thruput's network, the address of our contract there and the asset, as attestations name them.
    pub network: BytesN<32>,
    pub thruput: BytesN<32>,
    pub asset: BytesN<32>,

    /// What is locked here.
    pub token: Address,
    /// Guardian registries with the operators' keys and with the co-signers'.
    pub operators: Address,
    pub cosigners: Address,
    /// Receives the fees when somebody calls `collect`.
    pub treasury: Address,
    /// Ends stops, names the watchers and sets the smallest fees.
    pub council: Address,
    /// Each of them can stop locks, and releases for a while.
    pub watchers: Vec<Address>,

    /// Least and most that one lock may create on Thruput. The contract there has to refuse a burn outside of them too,
    /// because what is above `burst` or not above the fee is never released.
    pub minimum: i128,
    pub maximum: i128,
    /// Most that can be locked. The contract on Thruput never makes more than its own ceiling, which has to be at least
    /// this. What is locked above it could never be proven, and there is no way to take it back.
    pub ceiling: i128,
    /// Most that can be released at once.
    pub burst: i128,
    /// How much of that comes back per day, a little every second.
    pub per_day: i128,
    /// Fee in either direction: this many millionths of the amount, but at least what `fees` says.
    pub fee_ppm: i128,
    /// No smallest fee can ever be above this.
    pub fee_ceiling: i128,
    /// Time between announcing a higher smallest fee and charging it.
    pub fee_delay: u64,

    /// How long releases stay stopped, and how long the same watcher then has to wait.
    pub stop_length: u64,
    pub stop_pause: u64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// What belongs to the tokens on Thruput. All the escrow has beyond it are fees.
    pub locked: i128,
    /// What could be released at `at`.
    pub available: i128,
    pub at: u64,
}

/// Something that is on its way to Thruput.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub owner: Address,
    /// What is created on Thruput.
    pub units: i128,
    pub fee: i128,
    pub recipient: BytesN<32>,
    pub at: u64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stops {
    /// No locks until the council resumes them.
    pub locks: bool,
    /// No releases before this time.
    pub releases_until: u64,
    /// When each watcher last stopped releases, in the order of the settings.
    pub last: Vec<u64>,
}

#[contracttype]
pub enum Key {
    Config,
    State,
    Stops,
    Fees,
    Lock(BytesN<32>),
    Released(BytesN<32>),
}

/// The contract on Thruput reads exactly this out of a proof. Its shape is part of what both sides agreed on.
#[contractevent(topics = ["locked"])]
pub struct Locked {
    pub id: BytesN<32>,
    pub recipient: BytesN<32>,
    pub units: i128,
}

#[contractevent(topics = ["released"])]
pub struct Released {
    #[topic]
    pub to: Address,
    pub id: BytesN<32>,
    pub units: i128,
    pub fee: i128,
}

#[contractevent(topics = ["fees_set"])]
pub struct FeesSet {
    pub current: Fees,
    pub next: Fees,
    pub from: u64,
}
