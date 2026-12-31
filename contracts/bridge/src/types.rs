//! What the bridge stores, refuses and announces.

use soroban_sdk::{
    Address, Bytes, BytesN, Env, Vec, contractclient, contracterror, contractevent, contracttype,
};

/// Numbered from 100, apart from the issuer's and the asset contract's.
#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    BadConfig = 100,
    BadTransaction = 101,
    WrongScript = 102,
    TooFewConfirmations = 103,
    /// The light client has not seen a block for too long.
    StaleChain = 104,
    /// A coin was stolen, or coins do not cover tokens and open payouts.
    Closed = 105,
    /// A watcher stopped this direction, see `stops`.
    Stopped = 106,

    /// This deposit was credited or refused before.
    AlreadyKnown = 110,
    TooOld = 111,
    AmountTooSmall = 112,
    /// One of the bridge's own contracts, or one that does not exist.
    BadRecipient = 113,

    BadScript = 120,
    AlreadyRequested = 121,
    /// More than the vault may ever release at once.
    OverLimit = 122,
    /// Unknown, cancelled, or already approved. Also if ids are not in order.
    NotRequested = 123,

    /// Somebody else has the right to act first, or a large amount must wait.
    TooEarly = 130,
    /// Unknown, spent, or reserved by another record. Also if not in order.
    CoinNotFree = 131,
    /// Coins of two versions of the vault in one transaction.
    MixedVaults = 132,
    NotEnough = 133,
    /// The output back to the vault is too small to be worth spending.
    SmallChange = 134,
    /// The transaction would work without its smallest coin.
    SpareCoin = 135,
    TooLarge = 136,
    WindowFull = 137,

    /// No open record with this id.
    NoRecord = 140,
    /// The transaction is on record, so it proves no loss.
    OnRecord = 141,
    /// The transaction spends a listed coin. Report that first.
    SpendsListed = 142,
    NothingToDo = 143,
    /// A reorganization moved the coin, so its age is unknown. See `restore`.
    Moved = 144,

    NotAWatcher = 150,
    /// The same watcher stopped payouts less than `stop_pause` ago.
    StoppedRecently = 151,
}

/// The light client's interface, see `bitcoin-client`.
#[contractclient(name = "SpvClient")]
pub trait SpvInterface {
    fn verify(
        env: Env,
        height: u32,
        header: BytesN<80>,
        txid: BytesN<32>,
        index: u32,
        siblings: Bytes,
    ) -> Inclusion;
    fn hash_at(env: Env, height: u32) -> Option<BytesN<32>>;
    fn tip(env: Env) -> Tip;
}

/// The issuer's interface, see `issuer`.
#[contractclient(name = "IssuerClient")]
pub trait IssuerInterface {
    fn mint(env: Env, key: BytesN<32>, payments: Vec<(Address, i128)>);
    fn void(env: Env, key: BytesN<32>);
    fn burn(env: Env, amount: i128);
    fn available(env: Env) -> i128;
}

/// The guardian registry's interface, see `guardian-registry`.
#[contractclient(name = "RegistryClient")]
pub trait RegistryInterface {
    fn check(env: Env, transfer: Transfer, quorum: Quorum);
}

/// Where the money came from: a Bitcoin output.
#[contracttype]
#[derive(Clone)]
pub struct SourceEvent {
    /// Hash of the genesis block.
    pub network: BytesN<32>,
    /// SHA-256 of the output's script.
    pub emitter: BytesN<32>,
    /// Transaction id. All hashes are in the byte order Bitcoin hashes them in.
    pub id: BytesN<32>,
    pub index: u32,
}

/// What the guardians sign for a deposit, next to the network and the address of
/// the registry.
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

/// The part of an attestation that the bridge cannot know by itself.
#[contracttype]
#[derive(Clone)]
pub struct Attestation {
    pub guardian_set: u32,
    pub expiry: u64,
    pub quorum: Quorum,
}

#[contracttype]
#[derive(Clone)]
pub struct Inclusion {
    pub hash: BytesN<32>,
    pub confirmations: u32,
    pub work: u128,
    pub tip_time: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct Period {
    pub bits: u32,
    pub first_time: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct Tip {
    pub height: u32,
    pub hash: BytesN<32>,
    pub work: u128,
    pub time: u32,
    pub period: Period,
    pub previous_period: Period,
}

/// Amounts are satoshis, times are seconds of the Stellar ledger, and ages are
/// Bitcoin blocks, unless it says otherwise.
#[contracttype]
#[derive(Clone)]
pub struct Config {
    pub spv: Address,
    pub token: Address,
    pub issuer: Address,
    pub registry: Address,
    /// Receives the fees, as tokens, when somebody calls `pay_fees`.
    pub treasury: Address,
    /// Our server. May approve without waiting and move coins inside the vault.
    /// Never decides where money goes.
    pub relayer: Address,
    /// Accounts of the operators and of the co-signers. Both together name the
    /// next holders of the vault. The first one also ends stops and names the
    /// relayer and the watchers.
    pub council: Address,
    pub cosigner_council: Address,
    /// Each of them can stop credits, and payouts for a while.
    pub watchers: Vec<Address>,
    /// Hash of Bitcoin's genesis block, in the byte order of a header.
    pub bitcoin_network: BytesN<32>,

    /// Depth at which a deposit is credited.
    pub min_confirmations: u32,
    /// Depth at which a spent coin counts as spent for good.
    pub final_confirmations: u32,
    /// Oldest age at which a deposit is credited or used for a payout.
    pub fresh: u32,
    /// Age at which a depositor can take an unspent deposit back.
    pub refund_after: u32,
    /// Age at which the recovery holders can move a coin of the vault.
    pub recover_after: u32,
    /// Seconds the light client's tip may lag behind this ledger's time.
    pub max_lag: u32,

    /// Smallest deposit that is credited and smallest payout.
    pub min_amount: i64,
    /// Smallest output back to the vault.
    pub min_coin: i64,
    /// Fee in either direction, in the token's unit: this many millionths of
    /// the amount, but at least `fee_min`.
    pub fee_ppm: i64,
    pub fee_min: i64,

    /// Most that can be released at once, all of which comes back in `window`.
    pub window_sats: i64,
    pub window: u64,
    /// Payouts from this size on wait for `large_delay`.
    pub large_sats: i64,
    pub large_delay: u64,
    /// Head start of the relayer over everybody else.
    pub patience: u64,

    /// How long a watcher stops payouts, and how long the same one has to wait
    /// before doing it again, counted from the last time.
    pub stop_length: u64,
    pub stop_pause: u64,
}

/// The keys of one version of the vault, compressed, 33 bytes each.
#[contracttype]
#[derive(Clone)]
pub struct Keys {
    pub quorum: u32,
    pub operators: Bytes,
    pub cosign: u32,
    pub cosigners: Bytes,
    pub recover: u32,
    pub recovery: Bytes,
}

#[contracttype]
#[derive(Clone)]
pub struct Vault {
    pub keys: Keys,
    pub script_pubkey: BytesN<34>,
    /// Most bytes of witness that spending a coin and a deposit can need.
    pub witness: u32,
    pub deposit_witness: u32,
}

/// What a deposit address stands for.
#[contracttype]
#[derive(Clone)]
pub struct Terms {
    pub version: u32,
    pub to: Address,
    pub salt: u32,
    /// Hash of the key that can take the deposit back.
    pub refund: BytesN<20>,
}

#[contracttype]
#[derive(Clone)]
pub struct Proof {
    pub height: u32,
    pub header: BytesN<80>,
    pub index: u32,
    pub siblings: Bytes,
}

#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Coin {
    /// Part of the reserve and available.
    Free = 0,
    /// Input of a recorded transaction that may still be mined.
    Reserved = 1,
    /// Spent by a recorded transaction.
    Spent = 2,
    /// Spent by a transaction that is not on record.
    Taken = 3,
    /// A credited deposit whose block left the best chain. Does not count.
    Missing = 4,
}

#[contracttype]
#[derive(Clone)]
pub struct CoinRecord {
    pub state: Coin,
    pub sats: i64,
    pub height: u32,
    pub block: BytesN<32>,
    /// A deposit, which its depositor can take back one day. Otherwise a coin
    /// of the vault, which the recovery holders can move one day.
    pub deposit: bool,
    /// The version of the vault that holds it.
    pub version: u32,
    /// The last record that reserved it.
    pub order: Option<BytesN<32>>,
}

#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Stage {
    /// Tokens in escrow. The owner can take them back alone.
    Requested = 0,
    /// Tokens burned, and the payout is on record.
    Approved = 1,
    Paid = 2,
    /// Tokens burned, but the recorded transaction can never be mined. Can be
    /// approved again without burning again.
    Unpaid = 3,
    Cancelled = 4,
}

/// Somebody the vault owes bitcoin, or will once the owner's tokens are burned.
#[contracttype]
#[derive(Clone)]
pub struct Withdrawal {
    pub owner: Address,
    /// Tokens taken, of which `fee` go to the treasury. Zero for a refund.
    pub units: i64,
    pub fee: i64,
    pub sats: i64,
    pub script: Bytes,
    pub at: u64,
    pub stage: Stage,
    /// The last record that pays it.
    pub order: Option<BytesN<32>>,
}

#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Status {
    Open = 0,
    /// Mined.
    Done = 1,
    /// A coin is gone, so it can never be mined.
    Lost = 2,
}

/// A Bitcoin transaction the holders of the vault may sign, stored under its id.
/// A payout, a refund and a move of the vault's own coins all look like this.
#[contracttype]
#[derive(Clone)]
pub struct Order {
    pub status: Status,
    /// The unsigned transaction.
    pub raw: Bytes,
    /// Version of the vault that has to sign.
    pub version: u32,
    /// Version of the vault that gets the rest.
    pub to: u32,
    /// Outputs to payees. They come first, then `parts` outputs to the vault.
    pub payees: u32,
    pub parts: u32,
    pub total: i64,
    /// What leaves the vault.
    pub pays: i64,
    /// Returns one deposit to its depositor.
    pub refund: bool,
    /// Ids of what it pays, 32 bytes each, in the order of the outputs.
    pub withdrawals: Bytes,
}

/// `reserve = issued + owed + surplus`, in satoshis.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Books {
    /// Listed coins, reserved ones included.
    pub reserve: i64,
    /// Tokens that were created and not burned, those in escrow included.
    pub issued: i64,
    /// Approved and not paid, refused and not refunded.
    pub owed: i64,
    /// Collected fees that wait for `pay_fees`. They are tokens, so `issued`
    /// has them too.
    pub fees: i64,
    /// Released recently. Drains at `window_sats` per `window`.
    pub level: i64,
    pub level_at: u64,
    /// The holders of the vault let a coin go without a record. Ends when others
    /// take over.
    pub stolen: bool,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stops {
    /// No credits until the council resumes them.
    pub credits: bool,
    /// No approvals before this time.
    pub payouts_until: u64,
    /// When each watcher last stopped payouts, in the order of the settings.
    pub last: Vec<u64>,
}

/// What one more transfer may be worth right now, in satoshis. Stops and
/// `Closed` are not part of it.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    pub credit: i64,
    pub payout: i64,
}

#[contracttype]
pub enum Key {
    Config,
    Version,
    /// Oldest version whose deposits are still credited.
    Trusted,
    Stops,
    Vault(u32),
    /// Its own entry: calls that do not touch the books never conflict.
    Books,
    /// Outpoint: transaction id and output index.
    Coin(BytesN<36>),
    /// What the address of a deposit stands for. Without it nobody could sign for
    /// the coin.
    Terms(BytesN<36>),
    Withdrawal(BytesN<32>),
    Order(BytesN<32>),
}

#[contractevent(topics = ["credited"])]
pub struct Credited {
    #[topic]
    pub to: Address,
    pub outpoint: BytesN<36>,
    pub sats: i64,
}

#[contractevent(topics = ["requested"])]
pub struct Requested {
    #[topic]
    pub owner: Address,
    pub id: BytesN<32>,
}

#[contractevent(topics = ["cancelled"])]
pub struct Cancelled {
    pub id: BytesN<32>,
}

/// Signers act on this. The record has all they need to write the transaction
/// themselves and compare the id.
#[contractevent(topics = ["recorded"])]
pub struct Recorded {
    #[topic]
    pub txid: BytesN<32>,
    /// Ids, 32 bytes each, in the order of the outputs.
    pub withdrawals: Bytes,
}

#[contractevent(topics = ["settled"])]
pub struct Settled {
    #[topic]
    pub txid: BytesN<32>,
}

#[contractevent(topics = ["taken"])]
pub struct Taken {
    pub outpoint: BytesN<36>,
    pub txid: BytesN<32>,
    pub books: Books,
}

#[contractevent(topics = ["credits_stopped"])]
pub struct CreditsStopped {
    pub by: Address,
}

#[contractevent(topics = ["credits_resumed"])]
pub struct CreditsResumed {}

#[contractevent(topics = ["payouts_stopped"])]
pub struct PayoutsStopped {
    pub by: Address,
    pub until: u64,
}

#[contractevent(topics = ["payouts_resumed"])]
pub struct PayoutsResumed {}

#[contractevent(topics = ["appointed"])]
pub struct Appointed {
    pub relayer: Address,
    pub watchers: Vec<Address>,
}

/// New holders of the vault.
#[contractevent(topics = ["rotated"])]
pub struct Rotated {
    #[topic]
    pub version: u32,
    pub script_pubkey: BytesN<34>,
}
