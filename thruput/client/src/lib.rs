//! Believes Stellar's validators, and nobody else, about which ledgers there are.
//!
//! Anybody may bring a ledger. What counts is that enough of the validators named in the settings signed that the ledger
//! after it is decided, and that the transaction set they decided on names it. There is no owner and nothing can be
//! changed after the set-up. Whoever does not trust the settings can read them.
#![cfg_attr(not(feature = "dev"), no_std)]

extern crate alloc;

use alloc::vec::Vec;
use thruput_sdk::block::get_block_timepoint;
use thruput_sdk::crypto::{sha256, verify_signature_ed25519};
use thruput_sdk::storage::{Deletable, Map, Value};
use thruput_sdk::{
    ContractAddress, Ed25519PublicKey, Ed25519Signature, NoneIfMissing, OrThrow, contract,
    contract_exception, contract_type, ensure, get_caller, storage, throw,
};
use toketoke_stellar_proof::hash::Hash;
use toketoke_stellar_proof::header::{Header, made_for};
use toketoke_stellar_proof::statement::{Before, Decided, Envelope, LONGEST};
use toketoke_stellar_proof::{Bytes32, Malformed};

pub mod deposit;

thruput_sdk::declare_mock_contract!();

/// Most validators that the settings can name. More would not fit into the 1,024 bytes that a method can return.
pub const MOST_VALIDATORS: usize = 30;
/// After this long anybody may delete a ledger, or a set that somebody began and did not finish. Both can be brought
/// again at any time. Whoever deletes it gets what was paid for the entry.
pub const KEPT: u64 = 86_400_000_000_000;

#[contract_exception]
pub enum Error {
    AlreadySetUp = 1,
    BadSettings = 2,
    /// Some bytes are not what they should be.
    Malformed = 3,
    /// Signed by a key that is not in the settings, or twice by the same.
    NotAValidator = 4,
    BadSignature = 5,
    /// The statements are not about the same decision.
    Disagreement = 6,
    TooFewSignatures = 7,
    /// The transaction set is not the one that was decided on.
    WrongSet = 8,
    /// The header is not the one that the decision names.
    WrongHeader = 9,
    /// Another header with this sequence is known. Stellar forked, or the settings name the wrong validators.
    Conflict = 10,
    /// Nothing was begun, or the piece is not the next one.
    WrongPiece = 11,
    /// The ledger after this one is not known.
    UnknownLedger = 12,
    TooEarly = 13,
    /// Signed before `since`.
    TooOld = 14,
}

/// Final.
#[contract_type]
#[cfg_attr(feature = "dev", derive(Debug, Clone, PartialEq, Eq))]
pub struct Settings {
    /// The hash of the passphrase of the Stellar network.
    pub network: Bytes32,
    /// How many of the validators have to have signed.
    pub quorum: u32,
    /// Strictly ascending.
    pub validators: Vec<Bytes32>,
    /// No decision that closed before this counts, in seconds since 1970. A test network starts again from ledger 1, with the
    /// same passphrase and the same validators, and what they signed before is still signed. Ledgers from before can be
    /// reached with `link`.
    pub since: u64,
    /// What a new entry costs its caller, in the smallest unit of Thruput's coin: a ledger, and a set that is not complete.
    /// Whoever deletes the entry gets it back. Has to be more than Thruput's deposit for it.
    pub ledger: i64,
    pub reading: i64,
}

/// What is known about a ledger of Stellar.
#[contract_type]
#[derive(Clone)]
#[cfg_attr(feature = "dev", derive(Debug, PartialEq, Eq))]
pub struct Ledger {
    pub hash: Bytes32,
    pub previous: Bytes32,
    /// The hash of the results of its transactions.
    pub results: Bytes32,
    /// When it was brought here, in nanoseconds.
    pub at: u64,
}

/// A transaction set that does not fit into one call, as far as it was read.
#[contract_type]
pub struct Reading {
    pub sequence: u32,
    /// What its hash has to be.
    pub set: Bytes32,
    pub ledger: Ledger,
    pub state: [u32; 8],
    pub length: u64,
    pub rest: [u8; 64],
}

#[storage]
pub struct Stellar {
    settings: Value<Settings>,
    ledgers: Map<u32, Value<Ledger>>,
    /// One for each caller, so that nobody can spoil what another one began.
    readings: Map<ContractAddress, Value<Reading>>,
}

#[contract(client = StellarClient, throws = Error)]
impl Stellar {
    /// Works once. It has to run in the transaction that deploys the contract, or somebody else may be faster.
    #[contract(effect = "stateChanging")]
    pub fn set_up(&mut self, settings: &Settings) {
        ensure(
            self.settings.try_get().none_if_missing().is_none(),
            Error::AlreadySetUp,
        );
        let count = settings.validators.len();
        ensure(
            count <= MOST_VALIDATORS
                && settings.quorum as usize <= count
                && settings.quorum as usize > count / 2
                && settings.validators.is_sorted_by(|a, b| a < b)
                && settings.ledger > 0
                && settings.reading > 0,
            Error::BadSettings,
        );
        // Exclusive, so that of two in one block only one is included.
        self.settings.set_exclusive(settings);
    }

    /// Brings a ledger: its header, the statements of enough validators about the ledger after it, and the transaction
    /// set of that one or the first piece of it. All of it is public in Stellar's archives.
    ///
    /// The set is empty if the validators dropped it, because then the statements name the header themselves.
    #[contract(effect = "stateChanging")]
    pub fn submit(&mut self, header: &[u8], statements: &[&[u8]], set: &[u8], last: bool) {
        let decided = self.decided(statements);
        let hash = *sha256(header);
        let header = read(Header::read(header));
        ensure(
            header.sequence.checked_add(1) == Some(decided.sequence),
            Error::WrongHeader,
        );
        let ledger = ledger(&header, hash);
        match decided.before {
            Before::Header(before) => {
                ensure(before == hash, Error::WrongHeader);
                ensure(set.is_empty() && last, Error::WrongSet);
                self.keep(header.sequence, &ledger);
            }
            Before::Set(expected) => {
                ensure(*read(made_for(set)) == hash, Error::WrongHeader);
                if last {
                    ensure(*sha256(set) == expected, Error::WrongSet);
                    self.keep(header.sequence, &ledger);
                } else {
                    let mut so_far = Hash::default();
                    so_far.update(set);
                    self.pause(header.sequence, expected, ledger, so_far);
                }
            }
        }
    }

    /// The next piece of the set that the caller began. `at` is how many bytes came before it.
    #[contract(effect = "stateChanging")]
    pub fn resume(&mut self, sequence: u32, at: u64, piece: &[u8], last: bool) {
        let caller = get_caller();
        let Some(reading) = self.readings.at(&caller).try_get().none_if_missing() else {
            throw(Error::WrongPiece)
        };
        ensure(
            reading.sequence == sequence && reading.length == at,
            Error::WrongPiece,
        );
        let mut so_far = Hash {
            state: reading.state,
            length: reading.length,
            rest: reading.rest,
        };
        so_far.update(piece);
        if last {
            ensure(so_far.finish() == reading.set, Error::WrongSet);
            self.drop_reading(&caller);
            self.keep(sequence, &reading.ledger);
        } else {
            self.pause(sequence, reading.set, reading.ledger, so_far);
        }
    }

    /// Brings the ledger before one that is known. Needs its header only.
    #[contract(effect = "stateChanging")]
    pub fn link(&mut self, header: &[u8]) {
        let hash = *sha256(header);
        let header = read(Header::read(header));
        let after = header
            .sequence
            .checked_add(1)
            .and_then(|after| self.ledger(after));
        ensure(
            after.or_throw(Error::UnknownLedger).previous == hash,
            Error::WrongHeader,
        );
        self.keep(header.sequence, &ledger(&header, hash));
    }

    #[contract(effect = "readOnly")]
    pub fn ledger(&self, sequence: u32) -> Option<Ledger> {
        self.ledgers.at(&sequence).try_get().none_if_missing()
    }

    /// Deletes an old ledger.
    #[contract(effect = "stateChanging")]
    pub fn forget(&mut self, sequence: u32) {
        let ledger = self.ledger(sequence).or_throw(Error::UnknownLedger);
        ensure(is_old(ledger.at), Error::TooEarly);
        self.ledgers.at_mut(&sequence).delete_exclusive();
        deposit::give_back(self.settings.get().ledger);
    }

    /// Deletes what somebody began long ago and did not finish.
    #[contract(effect = "stateChanging")]
    pub fn abandon(&mut self, who: &ContractAddress) {
        let reading = self
            .readings
            .at(who)
            .try_get()
            .none_if_missing()
            .or_throw(Error::WrongPiece);
        ensure(is_old(reading.ledger.at), Error::TooEarly);
        self.drop_reading(who);
    }

    /// How much of a set the caller `who` has brought, and for which ledger.
    #[contract(effect = "readOnly")]
    pub fn progress(&self, who: &ContractAddress) -> Option<(u32, u64)> {
        self.readings
            .at(who)
            .try_get()
            .none_if_missing()
            .map(|r| (r.sequence, r.length))
    }

    #[contract(effect = "readOnly")]
    pub fn settings(&self) -> Settings {
        self.settings.get()
    }
}

impl Stellar {
    /// What a quorum of the validators signed.
    fn decided(&self, statements: &[&[u8]]) -> Decided {
        let settings = self.settings.get();
        let mut buffer = [0; LONGEST + 36];
        let mut signed: u32 = 0;
        let mut decided = None;
        for statement in statements {
            let envelope = read(Envelope::read(statement));
            let place = settings
                .validators
                .binary_search(envelope.validator)
                .or_throw(Error::NotAValidator);
            ensure(signed & (1 << place) == 0, Error::NotAValidator);
            signed |= 1 << place;
            ensure(
                *decided.get_or_insert(envelope.decided) == envelope.decided,
                Error::Disagreement,
            );
            let good = verify_signature_ed25519(
                &Ed25519PublicKey::new(*envelope.validator),
                &Ed25519Signature::new(*envelope.signature),
                envelope.message(&settings.network, &mut buffer),
            );
            ensure(good, Error::BadSignature);
        }
        ensure(
            signed.count_ones() >= settings.quorum,
            Error::TooFewSignatures,
        );
        let decided = decided.or_throw(Error::TooFewSignatures);
        ensure(decided.closed >= settings.since, Error::TooOld);
        decided
    }

    fn keep(&mut self, sequence: u32, ledger: &Ledger) {
        match self.ledger(sequence) {
            Some(known) => ensure(known.hash == ledger.hash, Error::Conflict),
            None => {
                // Exclusive, so that of two relays in one block only one pays.
                self.ledgers.at_mut_exclusive(&sequence).set(ledger);
                deposit::take(self.settings.get().ledger);
            }
        }
    }

    fn pause(&mut self, sequence: u32, set: Bytes32, ledger: Ledger, so_far: Hash) {
        let Hash {
            state,
            length,
            rest,
        } = so_far;
        let caller = get_caller();
        if self.progress(&caller).is_none() {
            deposit::take(self.settings.get().reading);
        }
        self.readings.at_mut(&caller).set(&Reading {
            sequence,
            set,
            ledger,
            state,
            length,
            rest,
        });
    }

    fn drop_reading(&mut self, who: &ContractAddress) {
        self.readings.at_mut(who).delete_exclusive();
        deposit::give_back(self.settings.get().reading);
    }
}

fn ledger(header: &Header, hash: Bytes32) -> Ledger {
    Ledger {
        hash,
        previous: header.previous,
        results: header.results,
        at: now(),
    }
}

fn is_old(at: u64) -> bool {
    now() >= at.saturating_add(KEPT)
}

fn now() -> u64 {
    *get_block_timepoint()
}

fn read<T>(result: Result<T, Malformed>) -> T {
    result.or_throw(Error::Malformed)
}
