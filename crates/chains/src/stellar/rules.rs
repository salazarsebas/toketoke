//! What may be concluded from an answer, and what may not.

use std::time::Duration;

use stellar_xdr::TransactionResultCode;

/// One ledger as a server describes it. The time is the network's, never ours: a transaction may only be declared dead
/// by the clock that would have applied it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ledger {
    pub sequence: u32,
    /// Unix seconds.
    pub closed_at: u64,
}

/// First and last ledger that a server knows. "Not found" is a statement about this window and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub oldest: Ledger,
    pub latest: Ledger,
}

/// A signed transaction that was stored before it was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// Hash of the inner transaction. A fee bump does not change it, and the network finds a bumped transaction by it.
    pub hash: [u8; 32],
    /// Whose sequence number it uses.
    pub account: String,
    pub sequence: i64,
    /// The signed envelope. Empty once the attempt is over.
    pub xdr: Vec<u8>,
    /// Close time of the newest ledger when it was built.
    pub built_at: u64,
    /// No ledger that closes after this can contain it.
    pub valid_until: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Applied {
        ledger: u32,
    },
    /// It reached a ledger and changed nothing but its fee and its sequence number.
    Failed {
        ledger: u32,
    },
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Applied {
        ledger: u32,
    },
    /// Over. It can never take effect.
    Failed {
        ledger: u32,
    },
    /// Over. It can never take effect.
    Dead,
    /// It may still take effect, even if nobody has it.
    Open,
    /// The server no longer covers the time of this attempt, so its answer says nothing.
    Forgotten,
}

/// Judges an attempt by **one** answer. Two answers can come from two servers, one of them behind.
pub fn judge(attempt: &Attempt, found: Found, window: &Window) -> Verdict {
    match found {
        Found::Applied { ledger } => Verdict::Applied { ledger },
        Found::Failed { ledger } => Verdict::Failed { ledger },
        Found::NotFound if window.oldest.closed_at > attempt.built_at => Verdict::Forgotten,
        Found::NotFound if window.latest.closed_at > attempt.valid_until => Verdict::Dead,
        Found::NotFound => Verdict::Open,
    }
}

/// For an attempt that no server remembers, once the contract's own record shows that the effect is absent: can it still
/// run? `account_sequence` has to come from the same state as that record, and that state must not be older than `latest`.
///
/// If the account has reached the number, this attempt ran without effect or another one took its place.
pub fn can_still_run(attempt: &Attempt, account_sequence: i64, latest: Ledger) -> bool {
    account_sequence < attempt.sequence && latest.closed_at <= attempt.valid_until
}

/// How long to wait between building the last attempt and the next one, when `ended` attempts came to nothing.
///
/// The first ones follow at once. After that something is wrong that another transaction will not repair, and one that
/// fails in a ledger costs its fee. A person should hear about it from the fourth on.
pub fn pause(ended: u16) -> Duration {
    match ended {
        0..=3 => Duration::ZERO,
        n => Duration::from_secs(60 << (n - 4).min(4)),
    }
}

/// A server's answer to a transaction that was handed to it. **It never says what happened to the transaction.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// This server queued it. The next one may not know it, and it can still vanish.
    Queued,
    /// This server has it already.
    Duplicate,
    /// Its queue is full, or another transaction of the account is waiting, or this one was applied within the last ten
    /// ledgers.
    Later,
    /// This server does not take this copy. A transaction that was applied gets this too: `TxBadSeq` first, `TxTooLate`
    /// once its time bound has passed.
    Refused {
        code: TransactionResultCode,
        fee_wanted: i64,
    },
}

/// What we offer to get into a ledger, on top of the fee for resources. All in stroops per operation.
#[derive(Clone, Copy, Debug)]
pub struct Raise {
    /// For the first copy. The network's minimum is 100.
    pub start: u32,
    pub most: u32,
    /// Raise again after this much of the network's time.
    pub every: Duration,
}

impl Raise {
    /// Inclusion fee per operation for an attempt that has been waiting since `built_at`.
    ///
    /// A node replaces a waiting transaction only for ten times its fee, so there is no use in smaller steps. The
    /// answer depends on nothing but the clock of the ledger: a process that starts again bids the same.
    pub fn bid(&self, built_at: u64, now: u64) -> u32 {
        let steps = now.saturating_sub(built_at) / self.every.as_secs().max(1);
        let factor = 10u32
            .checked_pow(u32::try_from(steps).unwrap_or(u32::MAX))
            .unwrap_or(u32::MAX);
        self.start
            .saturating_mul(factor)
            .min(self.most.max(self.start))
    }
}
