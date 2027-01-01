//! A guardian is told where to look and nothing more. It reads both chains from two sources each, decides by rules its
//! operator set, and signs that or says why not. See the README for the list of checks.

pub mod deposit;
pub mod identity;
pub mod journal;
pub mod keys;
pub mod pace;
pub mod payout;
pub mod policy;
pub mod relay;
pub mod route;
pub mod thruput;
pub mod view;

use toketoke_chains::btc;

pub use identity::{Identity, Role};
pub use journal::Journal;
pub use pace::{Item, Outcome, Pace, turns};
pub use policy::Policy;
pub use view::{Burns, Gate, Hold, Ledger, Live, LiveGate, LiveHold};

/// Why nothing was signed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("a source did not answer: {0}")]
    Unreachable(String),
    #[error("the two sources do not say the same")]
    SourcesDisagree,
    #[error("the bridge is set up for another Bitcoin network")]
    WrongNetwork,
    #[error("a watcher has stopped credits")]
    CreditsStopped,
    #[error("a watcher has stopped payouts")]
    PayoutsStopped,
    #[error("the bridge recorded a loss: its vault is not trusted")]
    VaultLost,
    #[error("the bridge's books do not cover the tokens that exist")]
    BooksShort,
    #[error("the vault of version {0} asks for fewer signatures than this operator accepts")]
    WeakVault(u32),
    #[error("this key is not one of the {0} of that vault or guardian set")]
    NotMyKey(&'static str),
    #[error("Bitcoin does not know the transaction")]
    UnknownTransaction,
    #[error("the output does not pay the deposit address of these terms")]
    WrongScript,
    #[error("{sats} satoshis are below the minimum of {min}")]
    TooSmall { sats: u64, min: u64 },
    #[error("{sats} satoshis are more than this operator signs at once ({max})")]
    TooLarge { sats: u64, max: u64 },
    #[error("signing this would pass the daily or window limit of this operator")]
    OverWindow,
    #[error("{have} of {need} confirmations")]
    Unconfirmed { have: u32, need: u32 },
    #[error("the deposit is {age} blocks old, more than {max}")]
    TooOld { age: u32, max: u32 },
    #[error("the deposit is already spent")]
    Spent,
    #[error("the bridge already credited or refused this deposit")]
    AlreadyKnown,
    #[error("the bridge has no open payout with this id")]
    NoOrder,
    #[error("the vault of version {0} is not one of those in this operator's settings")]
    UnknownVault(u32),
    #[error("the vault of version {0} was replaced, and nothing goes back to it")]
    OldVault(u32),
    #[error("the record has more inputs, payees and parts than the bridge can write")]
    TooMany,
    #[error("the ledger's time and this machine's clock are too far apart")]
    ClockOff,
    #[error("an input is not a coin that the bridge reserved for this payout")]
    NotReserved,
    #[error("an input is not what the bridge says it is")]
    WrongCoin,
    #[error("a payee does not match a burned withdrawal of this payout")]
    WrongPayee,
    #[error("the fee kept from a withdrawal is higher than the published one")]
    FeeTooHigh,
    #[error("a large payout waits until {0}")]
    HeldUntil(u64),
    #[error("the transaction built here is not the one the bridge recorded")]
    WrongTransaction,
    #[error("this key already signed something that contradicts this")]
    Contradiction,
    #[error("the journal could not be written: {0}")]
    Journal(String),

    // Vaults on other networks
    #[error("the gateway is not set up as this operator's settings say")]
    WrongGateway,
    #[error("a server of the vault is on another network")]
    WrongChain,
    #[error("a registry of the gateway asks for fewer signatures than this operator accepts")]
    WeakRegistry,
    #[error("the vault has no such deposit that is final")]
    NoDeposit,
    #[error("the deposit was not sent to the address of this recipient")]
    WrongRecipient,
    #[error("only an account can be shared by many, and the recipient is a contract")]
    MemoNotAllowed,
    #[error("the recipient cannot receive these tokens now")]
    CannotReceive,
    #[error("{units} units wait at the address, and the vault takes no less than {min}")]
    NothingWaiting { units: u64, min: i128 },
    #[error("the gateway already created tokens for this deposit")]
    Credited,
    #[error("with this deposit there would be more tokens than the vault holds")]
    Uncovered,
    #[error("the gateway has no withdrawal with this id")]
    NoWithdrawal,
    #[error("the vault already paid this withdrawal")]
    Released,
    #[error("{units} units are more than this operator signs at once ({max})")]
    TooManyUnits { units: i128, max: u64 },

    // Thruput
    #[error("a source of Thruput is on another network")]
    WrongThruput,
    #[error("the escrow and the contract on Thruput are not those of this operator's settings")]
    WrongEscrow,
    #[error("Thruput has no burn with this number")]
    NoBurn,
    #[error("the escrow already paid for this burn")]
    BurnPaid,
    #[error("there are more tokens on Thruput than the escrow holds XLM for")]
    NotBacked,

    // The keys of those vaults
    #[error("the vault's groups {0} are not in this operator's settings")]
    UnknownGroups(String),
    #[error("the guardians named other groups, {0}, and a sign of life would take their place")]
    ChangePending(String),
    #[error("the recovery holders named the groups {0}, which this operator expects")]
    RecoveryExpected(String),
    #[error("a vault refuses these groups")]
    BadGroups,
    #[error("the groups that wait in the vault are not these")]
    NotPending,
    #[error(
        "the vault takes this only from {from} on, and the signatures would be good until {until}"
    )]
    TooEarly { from: u64, until: u64 },
    #[error("signatures are good for 7 days at most, and not in the past")]
    BadExpiry,
}

/// The time of the ledger. Both sources say it, and the earlier one is used.
pub(crate) async fn clock<L: Ledger>(ledgers: &[L; 2]) -> Result<u64, Refusal> {
    let (a, b) = tokio::join!(ledgers[0].now(), ledgers[1].now());
    one_time(a.map_err(unreachable)?, b.map_err(unreachable)?)
}

pub(crate) fn one_time(a: u64, b: u64) -> Result<u64, Refusal> {
    match a.abs_diff(b) <= 60 {
        true => Ok(a.min(b)),
        false => Err(Refusal::SourcesDisagree),
    }
}

/// Two servers that agree on a wrong time would lift the limits per day and window, so the time also has to be near
/// this machine's clock.
pub fn check_own_clock(ledger: u64, own: u64) -> Result<(), Refusal> {
    match ledger.abs_diff(own) <= 600 {
        true => Ok(()),
        false => Err(Refusal::ClockOff),
    }
}

pub(crate) fn unreachable(e: impl std::fmt::Display) -> Refusal {
    Refusal::Unreachable(e.to_string())
}

/// Blocks on top of a transaction's block, with that one.
pub(crate) async fn depth<B: btc::Chain>(
    bitcoin: &B,
    txid: &btc::bitcoin::Txid,
) -> Result<u32, Refusal> {
    let height = bitcoin
        .tx_height(txid)
        .await
        .map_err(unreachable)?
        .ok_or(Refusal::UnknownTransaction)?;
    let tip = bitcoin.tip().await.map_err(unreachable)?;
    Ok(btc::confirmations(tip.height, height))
}

/// The transaction with this id, checked to be it.
pub(crate) async fn transaction<B: btc::Chain>(
    bitcoin: &B,
    txid: &btc::bitcoin::Txid,
) -> Result<btc::bitcoin::Transaction, Refusal> {
    let raw = bitcoin
        .raw_tx(txid)
        .await
        .map_err(unreachable)?
        .ok_or(Refusal::UnknownTransaction)?;
    let tx = btc::proof::parse_tx(&raw).map_err(unreachable)?;
    match tx.compute_txid() == *txid {
        true => Ok(tx),
        false => Err(unreachable("another transaction than the one asked for")),
    }
}
