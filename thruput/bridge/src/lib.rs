//! The token tkXLM on Thruput, and the only way to create it.
//!
//! A `mint` needs a proof that the escrow on Stellar took in the same amount. It is checked here, down to signatures of
//! Stellar's validators, and no guardian takes part. The way back is the weaker direction: `burn` leaves a record, and
//! guardians have to be believed when they tell the escrow about it.
//!
//! There are no keys, no roles and no upgrade.
#![cfg_attr(not(feature = "dev"), no_std)]

extern crate alloc;

use alloc::vec::Vec;
use thruput_erc20_if::{MintEvent, TransferEvent};
use thruput_sdk::block::get_block_timepoint;
use thruput_sdk::crypto::sha256;
use thruput_sdk::storage::{Balance, Deletable, Map, NNInt, Value};
use thruput_sdk::{
    ContractAddress, Event, NoneIfMissing, OrThrow, contract, contract_exception, contract_type,
    ensure, get_caller, log_event, storage, throw,
};
use toketoke_stellar_proof::event::{self, Lock};
use toketoke_stellar_proof::hash::Hash;
use toketoke_stellar_proof::results::{Outcome, PACKED, Walk};
use toketoke_stellar_proof::{Bytes32, Malformed};
use toketoke_thruput_client::{StellarClient, deposit};

mod token;

pub use token::DECIMALS;

thruput_sdk::declare_mock_contract!();

const NANOSECONDS_PER_DAY: i128 = 86_400_000_000_000;
/// After this long anybody may delete results that somebody began to bring. They can be brought again.
pub const KEPT: u64 = 86_400_000_000_000;

const MOST_UNPAYABLE: usize = 16;

/// `SCAddressType` of Stellar, the two of its kinds that can be paid.
pub const ACCOUNT: u32 = 0;
pub const CONTRACT: u32 = 1;

#[contract_exception]
pub enum Error {
    AlreadySetUp = 1,
    BadSettings = 2,
    /// Some bytes are not what they should be, or the event is not a lock of the escrow.
    Malformed = 3,
    /// Nobody brought this ledger to the client yet.
    UnknownLedger = 4,
    /// These are not the results of that ledger.
    WrongResults = 5,
    /// The transaction is not in that ledger.
    NotThere = 6,
    /// It failed, or it called no contract.
    Failed = 7,
    /// The transaction returned and announced something else.
    WrongOutcome = 8,
    /// This lock was paid already.
    AlreadyPaid = 9,
    BadAmount = 10,
    /// More than the limit allows right now.
    TooFast = 11,
    /// More than may ever exist.
    TooMuch = 12,
    BadRecipient = 13,
    /// Nothing was begun, the piece is not the next one, or pieces are missing.
    WrongPiece = 14,
    TooEarly = 15,
    /// An address holds nothing or at least `smallest`, after receiving and after sending.
    TooSmall = 16,
}

/// What a new entry costs its caller, in the smallest unit of Thruput's coin. Each has to be more than Thruput's deposit for
/// it.
#[contract_type]
#[cfg_attr(feature = "dev", derive(Debug, Clone, PartialEq, Eq))]
pub struct Deposits {
    /// For each `mint`, for good.
    pub paid: i64,
    /// On top of it, if the recipient has no tokens yet.
    pub balance: i64,
    /// For each `burn`, for good.
    pub burn: i64,
    /// For results in pieces, if the caller has none here. Whoever deletes them gets it back.
    pub reading: i64,
    /// For the first allowance of an owner for a spender. The owner gets it back with `delete_allowance`.
    pub allowance: i64,
}

/// Final. Amounts are in the token's smallest unit, which is the asset's on Stellar.
#[contract_type]
#[cfg_attr(feature = "dev", derive(Debug, Clone, PartialEq, Eq))]
pub struct Settings {
    /// Our contract that knows Stellar's ledgers.
    pub client: ContractAddress,
    /// The escrow's contract id on Stellar. It follows from its creator and a salt, so it is known before the escrow is.
    pub escrow: Bytes32,
    /// Contracts on Stellar that the escrow never pays: its token and its two registries. Strictly ascending.
    pub unpayable: Vec<Bytes32>,
    /// Least and most of one burn. The escrow never releases what is not above its `fee_ceiling`, or above its `maximum`.
    /// Tokens burned for that would be gone for nothing.
    pub minimum: i128,
    pub maximum: i128,
    /// Most that can be created at once. A single lock above it could never be paid, so not less than the escrow's maximum.
    pub burst: i128,
    /// How much of that comes back per day, a little all the time.
    pub per_day: i128,
    /// Most that may exist.
    pub ceiling: i128,
    /// Least that an address holds, if it holds anything, and not more than `minimum`. Transfers create entries that nobody
    /// pays for, so this is what an entry costs there. `mint` and `burn` are paid for and do not have to keep to it.
    pub smallest: i128,
    pub deposits: Deposits,
}

/// What could be created at `at`.
#[contract_type]
#[cfg_attr(feature = "dev", derive(Debug, Clone, PartialEq, Eq))]
pub struct Bucket {
    pub available: i128,
    /// Nanoseconds.
    pub at: u64,
}

/// Who gets what was burned here: the parts of an `ScAddress`. Its XDR is `kind`, then for an account 4 zero bytes, then
/// `key`.
#[contract_type]
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "dev", derive(PartialEq, Eq))]
pub struct StellarAddress {
    /// `ACCOUNT` (G...) or `CONTRACT` (C...).
    pub kind: u32,
    /// The account's ed25519 key, or the contract's id.
    pub key: Bytes32,
}

/// Something the escrow owes. The tokens are gone.
#[contract_type]
#[cfg_attr(feature = "dev", derive(Debug, Clone, PartialEq, Eq))]
pub struct Burn {
    pub owner: ContractAddress,
    pub units: i128,
    pub recipient: StellarAddress,
    /// Nanoseconds.
    pub at: u64,
}

/// Results of a ledger that somebody brings in pieces.
#[contract_type]
pub struct Reading {
    pub sequence: u32,
    /// What their hash has to be.
    pub results: Bytes32,
    pub state: [u32; 8],
    pub length: u64,
    pub rest: [u8; 64],
    pub walk: [u8; PACKED],
    /// Complete and correct. What is in `walk` can be believed.
    pub done: bool,
    /// Nanoseconds.
    pub at: u64,
}

/// A lock was paid.
#[derive(Event, Clone, Debug)]
pub struct Minted {
    #[topic]
    pub id: Bytes32,
    #[topic]
    pub recipient: ContractAddress,
    pub units: i128,
}

/// Guardians read the record with this number.
#[derive(Event, Clone, Debug)]
pub struct Burned {
    #[topic]
    pub number: u64,
    #[topic]
    pub owner: ContractAddress,
    pub units: i128,
    pub recipient: StellarAddress,
}

#[storage]
pub struct Bridge {
    settings: Value<Settings>,
    bucket: Value<Bucket>,
    paid: Map<Bytes32, Value<bool>>,
    /// How many burns there are. They are numbered from 0.
    count: Value<u64>,
    burns: Map<u64, Value<Burn>>,
    /// One for each caller, so that nobody can spoil what another one began.
    readings: Map<ContractAddress, Value<Reading>>,
    /// What is above `smallest`. So transfers of one block add up, and together they cannot leave less than that either. Only
    /// `mint` and `burn` leave a negative number. Who holds nothing has no entry.
    balances: Map<ContractAddress, NNInt>,
    allowances: Map<ContractAddress, Map<ContractAddress, NNInt>>,
    supply: Balance,
}

#[contract(client = BridgeClient, throws = Error, emits(Minted, Burned))]
impl Bridge {
    /// Works once. It has to run in the transaction that deploys the contract, or somebody else may be faster. Not called
    /// `initialize`, because the token's interfaces have methods of that name.
    #[contract(effect = "stateChanging")]
    pub fn set_up(&mut self, settings: &Settings) {
        ensure(
            self.settings.try_get().none_if_missing().is_none(),
            Error::AlreadySetUp,
        );
        let s = settings;
        // The asset's amounts are 64 bits, and with such numbers nothing below can overflow.
        let sound = s.minimum > 0
            && s.maximum >= s.minimum
            && s.burst >= s.maximum
            && s.ceiling >= s.burst
            && s.ceiling <= i128::from(i64::MAX)
            && s.per_day > 0
            && s.per_day <= i128::from(i64::MAX)
            && s.smallest > 0
            && s.smallest <= s.minimum
            && s.deposits.all().iter().all(|units| *units > 0)
            && s.escrow != [0; 32]
            && s.unpayable.len() <= MOST_UNPAYABLE
            && s.unpayable.is_sorted_by(|a, b| a < b);
        ensure(sound, Error::BadSettings);
        // Exclusive, so that of two in one block only one is included.
        self.settings.set_exclusive(settings);
        self.bucket.set_exclusive(&Bucket {
            available: s.burst,
            at: now(),
        });
        self.count.set_exclusive(&0);
    }

    /// Pays one lock to its recipient, once. Anybody may call it, and pays `deposits.paid`, and `deposits.balance` if the
    /// recipient has no tokens yet.
    ///
    /// `results` are all results of the ledger `sequence`, which the client has to know. `outcome` is what the Stellar
    /// transaction `transaction` returned, with all events, and `index` the place of the lock's event among them.
    #[contract(effect = "stateChanging")]
    pub fn mint(
        &mut self,
        sequence: u32,
        transaction: &[u8; 32],
        results: &[u8],
        outcome: &[u8],
        index: u32,
    ) {
        ensure(
            *sha256(results) == self.results_of(sequence),
            Error::WrongResults,
        );
        let mut walk = Walk::new(*transaction);
        read(walk.read(results));
        self.pay(&walk, outcome, index);
    }

    /// For results that do not fit into one call. Brings the first piece of them, which has to end where an item ends.
    #[contract(effect = "stateChanging")]
    pub fn begin(&mut self, sequence: u32, transaction: &[u8; 32], piece: &[u8], last: bool) {
        let expected = self.results_of(sequence);
        self.advance(
            sequence,
            expected,
            Hash::default(),
            Walk::new(*transaction),
            piece,
            last,
        );
    }

    /// The next piece of what the caller began. `at` is how many bytes came before it.
    #[contract(effect = "stateChanging")]
    pub fn resume(&mut self, sequence: u32, at: u64, piece: &[u8], last: bool) {
        let r = self.reading();
        ensure(
            !r.done && r.sequence == sequence && r.length == at,
            Error::WrongPiece,
        );
        let so_far = Hash {
            state: r.state,
            length: r.length,
            rest: r.rest,
        };
        self.advance(
            sequence,
            r.results,
            so_far,
            read(Walk::unpack(&r.walk)),
            piece,
            last,
        );
    }

    /// Like `mint`, with the results that the caller brought in pieces. They can be used again, because a transaction can
    /// have more than one lock in it.
    #[contract(effect = "stateChanging")]
    pub fn mint_resumed(&mut self, outcome: &[u8], index: u32) {
        let r = self.reading();
        ensure(r.done, Error::WrongPiece);
        self.pay(&read(Walk::unpack(&r.walk)), outcome, index);
    }

    /// Deletes what somebody brought long ago.
    #[contract(effect = "stateChanging")]
    pub fn abandon(&mut self, who: &ContractAddress) {
        let reading = self
            .readings
            .at(who)
            .try_get()
            .none_if_missing()
            .or_throw(Error::WrongPiece);
        ensure(now() >= reading.at.saturating_add(KEPT), Error::TooEarly);
        // Exclusive, so that of two in one block only one is paid back.
        self.readings.at_mut(who).delete_exclusive();
        deposit::give_back(self.settings.get().deposits.reading);
    }

    /// Destroys the caller's tokens, so that the escrow on Stellar owes `units` to `recipient`. Gives the number of the
    /// record. What happens next depends on guardians. Costs `deposits.burn`.
    #[contract(effect = "stateChanging")]
    pub fn burn(&mut self, units: i128, recipient: &StellarAddress) -> u64 {
        let settings = self.settings.get();
        ensure(
            (settings.minimum..=settings.maximum).contains(&units),
            Error::BadAmount,
        );
        ensure(settings.can_pay(recipient), Error::BadRecipient);
        let owner = get_caller();
        self.destroy(&settings, &owner, units);
        deposit::take(settings.deposits.burn);
        let number = self.count.get();
        // Exclusive, so that no two burns of one block get the same number.
        self.count.set_exclusive(&(number + 1));
        self.burns.at_mut_exclusive(&number).set(&Burn {
            owner,
            units,
            recipient: *recipient,
            at: now(),
        });
        log_event(&Burned {
            number,
            owner,
            units,
            recipient: *recipient,
        });
        number
    }

    #[contract(effect = "readOnly")]
    pub fn burned(&self, number: u64) -> Option<Burn> {
        self.burns.at(&number).try_get().none_if_missing()
    }

    /// How many burns there are. Their numbers start at 0.
    #[contract(effect = "readOnly")]
    pub fn burns(&self) -> u64 {
        self.count.get()
    }

    /// Whether the lock with this id was paid.
    #[contract(effect = "readOnly")]
    pub fn paid(&self, id: &[u8; 32]) -> bool {
        self.paid.at(id).try_get().none_if_missing().is_some()
    }

    /// Most that one call could create now.
    #[contract(effect = "readOnly")]
    pub fn available(&self) -> i128 {
        let settings = self.settings.get();
        self.refilled(&settings)
            .min(settings.ceiling - self.supply.get())
    }

    /// How much of the results the caller `who` has brought, for which ledger, and whether that is all.
    #[contract(effect = "readOnly")]
    pub fn progress(&self, who: &ContractAddress) -> Option<(u32, u64, bool)> {
        self.readings
            .at(who)
            .try_get()
            .none_if_missing()
            .map(|r| (r.sequence, r.length, r.done))
    }

    #[contract(effect = "readOnly")]
    pub fn settings(&self) -> Settings {
        self.settings.get()
    }
}

impl Deposits {
    fn all(&self) -> [i64; 5] {
        [
            self.paid,
            self.balance,
            self.burn,
            self.reading,
            self.allowance,
        ]
    }
}

impl Settings {
    /// Whether the escrow could ever release to this address. What only Stellar knows, like whether an account exists, is
    /// not seen here. That can still change there, and until then the release can be repeated.
    fn can_pay(&self, to: &StellarAddress) -> bool {
        let ours = || to.key == self.escrow || self.unpayable.contains(&to.key);
        to.key != [0; 32] && (to.kind == ACCOUNT || to.kind == CONTRACT && !ours())
    }
}

impl Bridge {
    fn results_of(&self, sequence: u32) -> Bytes32 {
        let client = StellarClient::new(&self.settings.get().client).with_read_only();
        client
            .ledger(sequence)
            .or_throw(Error::UnknownLedger)
            .results
    }

    fn reading(&self) -> Reading {
        self.readings
            .at(&get_caller())
            .try_get()
            .none_if_missing()
            .or_throw(Error::WrongPiece)
    }

    fn advance(
        &mut self,
        sequence: u32,
        results: Bytes32,
        hash: Hash,
        mut walk: Walk,
        piece: &[u8],
        last: bool,
    ) {
        let mut so_far = hash;
        so_far.update(piece);
        read(walk.read(piece));
        if last {
            ensure(so_far.clone().finish() == results, Error::WrongResults);
            read(walk.finish());
        }
        let Hash {
            state,
            length,
            rest,
        } = so_far;
        let reading = Reading {
            sequence,
            results,
            state,
            length,
            rest,
            walk: walk.pack(),
            done: last,
            at: now(),
        };
        let caller = get_caller();
        if self.progress(&caller).is_none() {
            deposit::take(self.settings.get().deposits.reading);
        }
        self.readings.at_mut(&caller).set(&reading);
    }

    /// The walk has read the true results of a ledger.
    fn pay(&mut self, walk: &Walk, outcome: &[u8], index: u32) {
        let settings = self.settings.get();
        let success = match read(walk.finish()) {
            Outcome::NotSeen => throw(Error::NotThere),
            Outcome::Nothing => throw(Error::Failed),
            Outcome::Success(hash) => hash,
        };
        ensure(*sha256(outcome) == success, Error::WrongOutcome);
        let Lock {
            id,
            recipient,
            units,
        } = read(event::lock(outcome, index, &settings.escrow));

        ensure(!self.paid(&id), Error::AlreadyPaid);
        // All transactions of a block see the same past, and equal writes of two of them would both be included. This one
        // has to be alone.
        self.paid.at_mut_exclusive(&id).set(&true);

        ensure(units > 0, Error::BadAmount);
        ensure(units <= settings.ceiling, Error::TooMuch);
        let available = self.refilled(&settings) - units;
        ensure(available >= 0, Error::TooFast);
        // Exclusive too: one mint in each block, so each of them knows how much there is.
        self.bucket.set_exclusive(&Bucket {
            available,
            at: now(),
        });
        ensure(
            self.supply.get() <= settings.ceiling - units,
            Error::TooMuch,
        );

        let recipient = ContractAddress::new(recipient);
        self.supply.increase(units);
        let mut cost = settings.deposits.paid;
        if self.held(&settings, &recipient).is_none() {
            cost += settings.deposits.balance;
        }
        self.credit(&settings, &recipient, units);
        deposit::take(cost);
        MintEvent::new(&recipient, units).log();
        log_event(&Minted {
            id,
            recipient,
            units,
        });
    }

    fn refilled(&self, settings: &Settings) -> i128 {
        let Bucket { available, at } = self.bucket.get();
        let passed = i128::from(now().saturating_sub(at));
        settings
            .burst
            .min(available + settings.per_day * passed / NANOSECONDS_PER_DAY)
    }
}

fn now() -> u64 {
    *get_block_timepoint()
}

fn read<T>(result: Result<T, Malformed>) -> T {
    result.or_throw(Error::Malformed)
}
