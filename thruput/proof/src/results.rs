//! Finds one transaction in the results of a ledger.
//!
//! All results before it have to be read, because it must be a result and not bytes inside of one. The walk goes from
//! item to item without a stack, so that it can stop after any of them and go on in another transaction: anybody can
//! fill a ledger with results that no single call could carry.

use crate::xdr::{Reader, demand};
use crate::{Bytes32, Malformed, Result};

/// The worst code of each kind of operation, in the order of `OperationType`. All between it and 0 are failures.
const WORST: [i32; 27] = [
    -4, -9, -12, -12, -12, -10, -8, -6, -7, -1, -4, -1, -12, -12, -5, -6, -3, -1, -5, -4, -3, -5,
    -8, -6, -5, -3, -3,
];
const WORST_TRANSACTION: i32 = -18;
const WORST_OPERATION: i32 = -6;

const FEE_BUMP_SUCCESS: i32 = 1;
const FEE_BUMP_FAILED: i32 = -13;
const SUCCESS: i32 = 0;
const FAILED: i32 = -1;
const NO_ISSUER: i32 = -9;

/// What comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Next {
    Count,
    Transaction,
    Operation,
    /// A trade inside an operation.
    Trade,
    /// What follows the trades of a path payment, or of an offer.
    Paid,
    Offer,
    Payout,
    Close,
    Nothing,
}

const ALL: [Next; 9] = [
    Next::Count,
    Next::Transaction,
    Next::Operation,
    Next::Trade,
    Next::Paid,
    Next::Offer,
    Next::Payout,
    Next::Close,
    Next::Nothing,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Walk {
    wanted: Bytes32,
    next: Next,
    after_trades: Next,
    transactions: u32,
    operations: u32,
    /// Trades or payouts.
    parts: u32,
    fee_bump: bool,
    /// The transaction being read is the wanted one, and it succeeded.
    ours: bool,
    found: Outcome,
}

/// Of the wanted transaction, as far as the walk has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    NotSeen,
    /// It failed, or it did not call a contract.
    Nothing,
    /// The hash of what the contract returned and of all events.
    Success(Bytes32),
}

/// For storage: 6 single bytes, 3 numbers, the two hashes.
pub const PACKED: usize = 82;

impl Walk {
    pub fn new(wanted: Bytes32) -> Self {
        Self {
            wanted,
            next: Next::Count,
            after_trades: Next::Nothing,
            transactions: 0,
            operations: 0,
            parts: 0,
            fee_bump: false,
            ours: false,
            found: Outcome::NotSeen,
        }
    }

    /// Reads one whole piece. It has to end where an item ends.
    pub fn read(&mut self, piece: &[u8]) -> Result<()> {
        let mut r = Reader::new(piece);
        while !r.is_empty() {
            self.step(&mut r)?;
        }
        Ok(())
    }

    /// Reads one item. The builder uses it to find out where pieces may end.
    pub fn step(&mut self, r: &mut Reader) -> Result<()> {
        match self.next {
            Next::Count => {
                self.transactions = r.u32()?;
                self.next = Next::Transaction;
            }
            Next::Transaction => self.transaction(r)?,
            Next::Operation => self.operation(r)?,
            Next::Trade => {
                trade(r)?;
                self.parts -= 1;
            }
            Next::Paid => {
                r.account()?;
                r.asset()?;
                r.u64()?;
                self.next = Next::Operation;
            }
            Next::Offer => {
                match r.u32()? {
                    0 | 1 => offer(r)?,
                    2 => {}
                    _ => return Err(Malformed),
                }
                self.next = Next::Operation;
            }
            Next::Payout => {
                r.account()?;
                r.u64()?;
                self.parts -= 1;
            }
            Next::Close => {
                if self.fee_bump {
                    r.exactly(0)?;
                }
                r.exactly(0)?;
                self.next = Next::Transaction;
            }
            Next::Nothing => return Err(Malformed),
        }
        self.settle();
        Ok(())
    }

    /// Leaves lists that have no items left, so that `next` always has bytes of its own.
    fn settle(&mut self) {
        if self.next == Next::Trade && self.parts == 0 {
            self.next = self.after_trades;
        }
        if self.next == Next::Payout && self.parts == 0 {
            self.next = Next::Operation;
        }
        if self.next == Next::Operation && self.operations == 0 {
            self.next = Next::Close;
        }
        if self.next == Next::Transaction && self.transactions == 0 {
            self.next = Next::Nothing;
        }
    }

    fn transaction(&mut self, r: &mut Reader) -> Result<()> {
        self.transactions -= 1;
        let wanted = *r.hash()? == self.wanted;
        r.u64()?; // the fee
        let mut code = r.i32()?;
        demand((WORST_TRANSACTION..=FEE_BUMP_SUCCESS).contains(&code))?;
        self.fee_bump = code == FEE_BUMP_SUCCESS || code == FEE_BUMP_FAILED;
        if self.fee_bump {
            let good = code == FEE_BUMP_SUCCESS;
            r.hash()?; // the transaction inside
            r.u64()?;
            code = r.i32()?;
            demand((WORST_TRANSACTION..=SUCCESS).contains(&code) && code != FEE_BUMP_FAILED)?;
            demand(good == (code == SUCCESS))?;
        }
        self.operations = if code == SUCCESS || code == FAILED {
            r.u32()?
        } else {
            0
        };
        self.ours = wanted && code == SUCCESS;
        if wanted {
            demand(self.found == Outcome::NotSeen)?;
            self.found = Outcome::Nothing;
        }
        self.next = Next::Operation;
        Ok(())
    }

    fn operation(&mut self, r: &mut Reader) -> Result<()> {
        self.operations -= 1;
        let code = r.i32()?;
        if code != 0 {
            return demand((WORST_OPERATION..0).contains(&code));
        }
        let kind = r.u32()? as usize;
        let worst = *WORST.get(kind).ok_or(Malformed)?;
        let code = r.i32()?;
        demand((worst..=0).contains(&code))?;
        if code != 0 {
            return if matches!(kind, 2 | 13) && code == NO_ISSUER {
                r.asset()
            } else {
                Ok(())
            };
        }
        match kind {
            2 | 13 => self.trades(r, Next::Paid)?,
            3 | 4 | 12 => self.trades(r, Next::Offer)?,
            8 => drop(r.u64()?),
            9 => {
                self.parts = r.u32()?;
                self.next = Next::Payout;
            }
            14 => drop(r.account()?), // a claimable balance has the shape of an account
            24 => {
                let hash = *r.hash()?;
                if self.ours {
                    // A transaction that calls a contract does nothing else.
                    demand(self.found == Outcome::Nothing)?;
                    self.found = Outcome::Success(hash);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn trades(&mut self, r: &mut Reader, after: Next) -> Result<()> {
        self.parts = r.u32()?;
        self.after_trades = after;
        self.next = Next::Trade;
        Ok(())
    }

    /// What became of the transaction, once every result was read.
    pub fn finish(&self) -> Result<Outcome> {
        demand(self.next == Next::Nothing)?;
        Ok(self.found)
    }

    pub fn pack(&self) -> [u8; PACKED] {
        let (found, hash) = match self.found {
            Outcome::NotSeen => (0, [0; 32]),
            Outcome::Nothing => (1, [0; 32]),
            Outcome::Success(hash) => (2, hash),
        };
        let mut packed = [0; PACKED];
        packed[0] = self.next as u8;
        packed[1] = self.after_trades as u8;
        packed[2] = self.fee_bump.into();
        packed[3] = self.ours.into();
        packed[4] = found;
        packed[6..10].copy_from_slice(&self.transactions.to_be_bytes());
        packed[10..14].copy_from_slice(&self.operations.to_be_bytes());
        packed[14..18].copy_from_slice(&self.parts.to_be_bytes());
        packed[18..50].copy_from_slice(&self.wanted);
        packed[50..].copy_from_slice(&hash);
        packed
    }

    pub fn unpack(packed: &[u8; PACKED]) -> Result<Self> {
        let state = |at: usize| ALL.get(packed[at] as usize).copied().ok_or(Malformed);
        let (next, after_trades) = (state(0)?, state(1)?);
        let mut r = Reader::new(&packed[6..]);
        let (transactions, operations, parts) = (r.u32()?, r.u32()?, r.u32()?);
        let (wanted, hash) = (*r.hash()?, *r.hash()?);
        let found = match packed[4] {
            0 => Outcome::NotSeen,
            1 => Outcome::Nothing,
            2 => Outcome::Success(hash),
            _ => return Err(Malformed),
        };
        Ok(Self {
            wanted,
            next,
            after_trades,
            transactions,
            operations,
            parts,
            fee_bump: packed[2] == 1,
            ours: packed[3] == 1,
            found,
        })
    }
}

/// `ClaimAtom`
fn trade(r: &mut Reader) -> Result<()> {
    match r.u32()? {
        0 => drop((r.hash()?, r.u64()?)),
        1 => drop((r.account()?, r.u64()?)),
        2 => drop(r.hash()?),
        _ => return Err(Malformed),
    }
    r.asset()?;
    r.u64()?;
    r.asset()?;
    r.u64().map(drop)
}

/// `OfferEntry`
fn offer(r: &mut Reader) -> Result<()> {
    r.account()?;
    r.u64()?;
    r.asset()?;
    r.asset()?;
    r.take(20)?; // amount, price, flags
    r.exactly(0)
}
