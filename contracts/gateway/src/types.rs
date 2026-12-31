//! What the gateway stores, refuses and announces.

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
    /// Fee in either direction: this many millionths of the amount, but at least `fee_min`.
    pub fee_min: i128,
    pub fee_ppm: i128,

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

/// The guardian registry's interface, see `guardian-registry`.
#[contractclient(name = "RegistryClient")]
pub trait RegistryInterface {
    fn check(env: Env, transfer: Transfer, quorum: Quorum);
}

/// Where the money came from: a deposit of a vault.
#[contracttype]
#[derive(Clone)]
pub struct SourceEvent {
    pub network: BytesN<32>,
    pub emitter: BytesN<32>,
    pub id: BytesN<32>,
    pub index: u32,
}

/// What the guardians sign for a deposit, next to the network and the address of the registry.
#[contracttype]
#[derive(Clone)]
pub struct Transfer {
    pub source: SourceEvent,
    pub asset: BytesN<32>,
    pub amount: u128,
    pub recipient: Address,
    pub guardian_set: u32,
    pub expiry: u64,
}

/// Bit i of `signers` names key i of the set. Signatures follow in that order.
#[contracttype]
#[derive(Clone)]
pub struct Quorum {
    pub signers: u32,
    pub signatures: Vec<BytesN<64>>,
}

/// The part of an attestation that the gateway cannot know by itself.
#[contracttype]
#[derive(Clone)]
pub struct Attestation {
    pub guardian_set: u32,
    pub expiry: u64,
    pub quorum: Quorum,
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
    Withdrawal(BytesN<32>),
}

#[contractevent(topics = ["credited"])]
pub struct Credited {
    #[topic]
    pub to: Address,
    pub id: BytesN<32>,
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
