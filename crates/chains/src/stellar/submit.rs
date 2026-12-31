//! For a caller that keeps the attempt itself: [`prepare`] builds and signs, the caller stores the bytes, [`follow`]
//! says what became of them and sends them again while they can still land. [`sender`](super::sender) does the same
//! behind a [`Journal`](super::Journal).

use std::time::Duration;

use stellar_xdr::{
    LedgerEntryData, LedgerKey, LedgerKeyAccount, Limits, ReadXdr, ScVal, TransactionEnvelope,
};

use super::{
    call::{self, Call, Draft, Key, Margin, Network, pay_for, sign_auth},
    rpc::{self, Rpc, Simulated, Transport},
    rules::{Attempt, Ledger, Raise, Sent, Verdict, can_still_run, judge},
};

/// How long a transaction can be applied. What is lost has to be waited for that long.
pub const LIFETIME: Duration = Duration::from_secs(45);
/// Inclusion fee in stroops per operation: what the first copy offers, the most, and how often it is raised.
pub const RAISE: Raise = Raise {
    start: 100,
    most: 100_000,
    every: Duration::from_secs(10),
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpc(#[from] rpc::Error),
    #[error(transparent)]
    Call(#[from] call::Error),
    #[error("the account {0} does not exist")]
    NoAccount(String),
    /// The simulation failed, so nothing was signed.
    #[error("the contract refused: {0}")]
    Refused(String),
}

/// What became of an attempt.
#[derive(Clone, Debug, PartialEq)]
pub enum Fate {
    Applied {
        ledger: u32,
        value: Option<Box<ScVal>>,
    },
    Failed {
        ledger: u32,
    },
    /// May still land.
    Open,
    /// Provably never will. If it was sent so long ago that the server has forgotten that time, it may have landed
    /// then: whoever wants to try again asks the contract first if the effect is there.
    Dead,
}

/// The last sequence number that the account used.
pub async fn sequence<T: Transport>(
    rpc: &Rpc<T>,
    account: &Key,
    at_least: u32,
) -> Result<i64, Error> {
    let key = LedgerKey::Account(LedgerKeyAccount {
        account_id: account.account().clone(),
    });
    let (_, entries) = rpc.entries(&[key], at_least).await?;
    match entries.into_iter().next().flatten().map(|e| e.data) {
        Some(LedgerEntryData::Account(a)) => Ok(a.seq_num.0),
        _ => Err(Error::NoAccount(account.address())),
    }
}

/// Simulates `call` and signs it with `source`, which also pays. `signers` are the accounts whose authorisation the
/// contract asks for, apart from `source`. Nothing is sent. What it builds on includes the ledger `at_least`.
pub async fn prepare<T: Transport>(
    rpc: &Rpc<T>,
    network: Network,
    source: &Key,
    signers: &[&Key],
    call: &Call,
    at_least: u32,
) -> Result<Attempt, Error> {
    let now = rpc.window().await?.latest;
    let seconds = LIFETIME.as_secs();
    let number = sequence(rpc, source, now.sequence.max(at_least)).await? + 1;
    let mut draft = Draft::new(source.account(), number, now.closed_at + seconds, call)?;
    let simulate = async |draft: &Draft| {
        let envelope = draft.envelope()?;
        for _ in 0..rpc::TRIES {
            let (ledger, answer) = match rpc.simulate(&envelope).await? {
                Simulated::Works(simulation) => (simulation.ledger, Ok(simulation)),
                Simulated::Refuses { ledger, why } => (ledger, Err(Error::Refused(why))),
            };
            if ledger >= at_least {
                return answer;
            }
            tokio::time::sleep(rpc::BEHIND).await;
        }
        Err(rpc::behind("simulateTransaction", at_least).into())
    };
    let mut simulation = simulate(&draft).await?;
    // A ledger takes more than a second, so this lasts as long as the transaction.
    let expires = simulation.ledger + u32::try_from(seconds).unwrap_or(u32::MAX);
    let auth = sign_auth(&simulation.auth, network, signers, expires)?;
    draft.authorise(auth)?;
    if !signers.is_empty() {
        // Now the server checks the signatures as well, and counts what that costs.
        simulation = simulate(&draft).await?;
    }
    draft.assemble(&simulation, &Margin::default(), RAISE.start)?;
    Ok(draft.sign(network, source, now.closed_at)?)
}

/// Reads an attempt back from the stored envelope and its two times.
pub fn resume(
    envelope: &[u8],
    network: Network,
    built_at: u64,
    valid_until: u64,
) -> Result<Attempt, Error> {
    let decoded =
        TransactionEnvelope::from_xdr(envelope, Limits::none()).map_err(call::Error::Xdr)?;
    let TransactionEnvelope::Tx(inner) = decoded else {
        return Err(call::Error::NotACall.into());
    };
    Ok(Attempt {
        hash: inner.tx.hash(network.0).map_err(call::Error::Xdr)?,
        account: inner.tx.source_account.to_string(),
        sequence: inner.tx.seq_num.0,
        xdr: envelope.to_vec(),
        built_at,
        valid_until,
    })
}

/// Looks the attempt up and judges it. Nothing is sent.
pub async fn look<T: Transport>(rpc: &Rpc<T>, attempt: &Attempt) -> Result<Fate, Error> {
    Ok(examine(rpc, attempt).await?.0)
}

/// What became of the attempt, and the latest ledger of the server that said so.
async fn examine<T: Transport>(rpc: &Rpc<T>, attempt: &Attempt) -> Result<(Fate, Ledger), Error> {
    let lookup = rpc.transaction(&attempt.hash).await?;
    let latest = lookup.window.latest;
    let fate = match judge(attempt, lookup.found, &lookup.window) {
        Verdict::Applied { ledger } => Fate::Applied {
            ledger,
            value: lookup.detail.and_then(|d| d.value).map(Box::new),
        },
        Verdict::Failed { ledger } => Fate::Failed { ledger },
        Verdict::Dead => Fate::Dead,
        Verdict::Open => Fate::Open,
        Verdict::Forgotten => {
            let account = Key::account_from(&attempt.account)?;
            let key = LedgerKey::Account(LedgerKeyAccount {
                account_id: account,
            });
            let (_, entries) = rpc.entries(&[key], latest.sequence).await?;
            let used = match entries.into_iter().next().flatten().map(|e| e.data) {
                Some(LedgerEntryData::Account(a)) => a.seq_num.0,
                _ => return Err(Error::NoAccount(attempt.account.clone())),
            };
            if can_still_run(attempt, used, latest) {
                Fate::Open
            } else {
                Fate::Dead
            }
        }
    };
    Ok((fate, latest))
}

/// Looks the attempt up and hands the same bytes to the server again while it can still land, with a fee bump paid by
/// `payer` that grows with its age.
pub async fn follow<T: Transport>(
    rpc: &Rpc<T>,
    network: Network,
    payer: &Key,
    attempt: &Attempt,
) -> Result<Fate, Error> {
    let (fate, latest) = examine(rpc, attempt).await?;
    if fate != Fate::Open {
        return Ok(fate);
    }
    let mut bid = RAISE.bid(attempt.built_at, latest.closed_at);
    // No answer to a send changes what we believe about the attempt.
    while let Ok(Sent::Refused {
        code: stellar_xdr::TransactionResultCode::TxInsufficientFee,
        ..
    }) = rpc.send(&pay_for(&attempt.xdr, network, payer, bid)?).await
    {
        if bid >= RAISE.most {
            break;
        }
        bid = bid.saturating_mul(10).min(RAISE.most);
    }
    Ok(Fate::Open)
}
