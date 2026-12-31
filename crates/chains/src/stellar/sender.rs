//! One step of a transfer, from "it should happen" to "it is on the ledger".

use std::{collections::HashMap, sync::Mutex, time::Duration};

use stellar_xdr::{
    LedgerEntryData, LedgerKey, LedgerKeyAccount, SorobanAuthorizationEntry, SorobanCredentials,
    TransactionResultCode,
};

use super::{
    call::{self, Call, Draft, Key, Margin, Network, pay_for, sign_auth},
    journal::{self, Journal, StepId},
    rpc::{self, Detail, Rpc, Simulated, Transport},
    rules::{Attempt, Ledger, Raise, Sent, Verdict, can_still_run, judge, pause},
};

/// How often to make a pass while an attempt is open.
pub const POLL: Duration = Duration::from_secs(1);

pub struct Step<'a> {
    pub id: StepId,
    pub call: Call,
    /// The contract's own record of the effect, if it keeps one. It has the last word, whoever caused it.
    pub marker: Option<LedgerKey>,
    /// Does this entry show the effect? `None` if there is no entry.
    pub reached: fn(Option<&LedgerEntryData>) -> bool,
    /// The account whose sequence number is used. Lent to this step alone until it is done.
    pub channel: &'a Key,
    /// Keys of the accounts whose authorisation the contract asks for.
    pub signers: Vec<&'a Key>,
}

#[derive(Debug)]
pub enum Progress {
    /// The effect is on the ledger. Record that, clear the attempts and give the channel back, all in one database
    /// transaction. Until then another pass says the same again.
    Done(Box<Outcome>),
    /// Nothing is decided. Make another pass after [`POLL`].
    Waiting { why: String },
    /// No attempt is open, and the contract would refuse a new one. That can change, so try again later, and tell a
    /// person if it lasts. The reason is for that person: do not decide by it.
    Refused { why: String },
}

#[derive(Debug)]
pub struct Outcome {
    /// A ledger in which the effect was there.
    pub ledger: u32,
    /// Hash and result of our transaction, or nothing if somebody else was first.
    pub ours: Option<([u8; 32], Option<Detail>)>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpc(#[from] rpc::Error),
    #[error(transparent)]
    Call(#[from] call::Error),
    #[error("journal: {0}")]
    Journal(#[source] journal::Error),
    #[error("the channel account {0} does not exist")]
    NoChannel(String),
}

pub struct Sender<T, J> {
    pub rpc: Rpc<T>,
    pub journal: J,
    pub network: Network,
    /// Pays all fees, so that there is one balance to watch. The channel accounts only lend their sequence numbers.
    pub payer: Key,
    pub raise: Raise,
    pub margin: Margin,
    /// How long an attempt can be applied. Under 10 seconds a server refuses it. What is lost has to be waited for
    /// that long.
    pub lifetime: Duration,
    /// Newest ledger in which each attempt was handed over. Only saves requests, a crash may forget it.
    handed_over: Mutex<HashMap<[u8; 32], u32>>,
}

struct State {
    ledger: u32,
    reached: bool,
    sequence: i64,
}

impl<T: Transport, J: Journal> Sender<T, J> {
    pub fn new(rpc: Rpc<T>, journal: J, network: Network, payer: Key) -> Self {
        Sender {
            rpc,
            journal,
            network,
            payer,
            raise: Raise {
                start: 100,
                most: 100_000,
                every: Duration::from_secs(10),
            },
            margin: Margin::default(),
            lifetime: Duration::from_secs(45),
            handed_over: Mutex::default(),
        }
    }

    /// Looks, decides, and acts at most once. May be interrupted at any point, repeated at any time, and run by two
    /// processes at once.
    pub async fn pass(&self, step: &Step<'_>) -> Result<Progress, Error> {
        let history = self
            .journal
            .history(&step.id)
            .await
            .map_err(Error::Journal)?;
        let mut open = None;
        let mut forgotten = Vec::new();
        let mut seen = 0;
        for attempt in &history.open {
            let lookup = self.rpc.transaction(&attempt.hash).await?;
            let latest = lookup.window.latest;
            seen = seen.max(latest.sequence);
            match judge(attempt, lookup.found, &lookup.window) {
                Verdict::Applied { ledger } => {
                    self.handed().remove(&attempt.hash);
                    return Ok(Progress::Done(Box::new(Outcome {
                        ledger,
                        ours: Some((attempt.hash, lookup.detail)),
                    })));
                }
                Verdict::Failed { .. } | Verdict::Dead => self.discard(attempt).await?,
                Verdict::Open => open = Some((attempt, latest)),
                Verdict::Forgotten => forgotten.push((attempt, latest)),
            }
        }

        // Record and sequence number in one answer, from a server that has seen every ledger we just judged by. If all
        // attempts are over and the effect is not in this state, then none of them can bring it any more.
        let state = self.state(step, seen).await?;
        if state.reached {
            return Ok(Progress::Done(Box::new(Outcome {
                ledger: state.ledger,
                ours: None,
            })));
        }
        for (attempt, latest) in forgotten {
            if can_still_run(attempt, state.sequence, latest) {
                open = Some((attempt, latest));
            } else {
                self.discard(attempt).await?;
            }
        }
        if let Some((attempt, latest)) = open {
            return Ok(Progress::Waiting {
                why: self.hand_over(attempt, latest).await?,
            });
        }

        let now = self.rpc.window().await?.latest;
        let rest =
            (history.last_built_at + pause(history.count).as_secs()).saturating_sub(now.closed_at);
        if rest > 0 {
            let why = format!(
                "{} attempts came to nothing, the next one follows in {rest} s",
                history.count
            );
            return Ok(Progress::Waiting { why });
        }
        let number = history.count + 1;
        let attempt = match self
            .build(step, state.sequence + 1, now, number.into())
            .await?
        {
            Ok(attempt) => attempt,
            Err((ledger, why)) => {
                // Perhaps because somebody did it a moment ago. The text does not say, the record does.
                let state = self.state(step, ledger).await?;
                return Ok(match state.reached {
                    true => Progress::Done(Box::new(Outcome {
                        ledger: state.ledger,
                        ours: None,
                    })),
                    false => Progress::Refused { why },
                });
            }
        };
        if !self
            .journal
            .store(&step.id, number, &attempt)
            .await
            .map_err(Error::Journal)?
        {
            return Ok(Progress::Waiting {
                why: "somebody else is working on this step".into(),
            });
        }
        let why = self.hand_over(&attempt, now).await?;
        Ok(Progress::Waiting { why })
    }

    /// Makes passes until the effect is there. For tools and tests: a worker makes one pass per job.
    pub async fn finish(
        &self,
        step: &Step<'_>,
        mut each: impl FnMut(&Progress),
    ) -> Result<Outcome, Error> {
        loop {
            let progress = self.pass(step).await?;
            each(&progress);
            match progress {
                Progress::Done(outcome) => return Ok(*outcome),
                Progress::Waiting { .. } => tokio::time::sleep(POLL).await,
                Progress::Refused { .. } => tokio::time::sleep(POLL * 5).await,
            }
        }
    }

    fn handed(&self) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], u32>> {
        // The map only saves requests, so a panic elsewhere cannot leave it in a harmful state.
        self.handed_over
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn state(&self, step: &Step<'_>, at_least: u32) -> Result<State, Error> {
        let channel = step.channel.account();
        let account = LedgerKey::Account(LedgerKeyAccount {
            account_id: channel.clone(),
        });
        let keys: Vec<LedgerKey> = step.marker.iter().cloned().chain([account]).collect();
        let (ledger, entries) = self.rpc.entries(&keys, at_least).await?;
        let mut entries = entries.into_iter().map(|e| e.map(|e| e.data));
        let reached = step.marker.is_some() && (step.reached)(entries.next().flatten().as_ref());
        match entries.next().flatten() {
            Some(LedgerEntryData::Account(a)) => Ok(State {
                ledger,
                reached,
                sequence: a.seq_num.0,
            }),
            _ => Err(Error::NoChannel(channel.to_string())),
        }
    }

    /// Simulates and signs. The inner error is the ledger in which the contract refused, and what it said.
    async fn build(
        &self,
        step: &Step<'_>,
        sequence: i64,
        now: Ledger,
        number: u32,
    ) -> Result<Result<Attempt, (u32, String)>, Error> {
        let seconds = self.lifetime.as_secs();
        let mut draft = Draft::new(
            step.channel.account(),
            sequence,
            now.closed_at + seconds,
            &step.call,
        )?;
        let mut simulation = match self.rpc.simulate(&draft.envelope()?).await? {
            Simulated::Works(simulation) => simulation,
            Simulated::Refuses { ledger, why } => return Ok(Err((ledger, why))),
        };
        // A ledger takes more than a second, so this lasts as long as the transaction.
        let expires = simulation.ledger + u32::try_from(seconds).unwrap_or(u32::MAX);
        let auth = sign_auth(&simulation.auth, self.network, &step.signers, expires)?;
        let by_transaction = |a: &SorobanAuthorizationEntry| {
            matches!(a.credentials, SorobanCredentials::SourceAccount)
        };
        let signed_apart = !auth.iter().all(by_transaction);
        draft.authorise(auth)?;
        if signed_apart {
            // Now the server checks the signatures as well, and counts what that costs.
            simulation = match self.rpc.simulate(&draft.envelope()?).await? {
                Simulated::Works(simulation) => simulation,
                Simulated::Refuses { ledger, why } => return Ok(Err((ledger, why))),
            };
        }
        draft.assemble(&simulation, &self.margin.times(number), self.raise.start)?;
        Ok(Ok(draft.sign(self.network, step.channel, now.closed_at)?))
    }

    /// Gives an open attempt to the server, once per ledger, at the price that its age calls for. Returns what the
    /// server said, for the log. **No answer changes what we believe about the attempt.**
    async fn hand_over(&self, attempt: &Attempt, now: Ledger) -> Result<String, Error> {
        let before = self.handed().insert(attempt.hash, now.sequence);
        if before.is_some_and(|ledger| ledger >= now.sequence) {
            return Ok("waiting for the next ledger".into());
        }
        let mut bid = self.raise.bid(attempt.built_at, now.closed_at);
        loop {
            let answer = self
                .rpc
                .send(&pay_for(&attempt.xdr, self.network, &self.payer, bid)?)
                .await;
            match answer {
                Ok(Sent::Refused {
                    code: TransactionResultCode::TxInsufficientFee,
                    ..
                }) if bid < self.raise.most => {
                    bid = bid.saturating_mul(10).min(self.raise.most);
                }
                Ok(answer) => {
                    return Ok(format!("offered {bid} stroops per operation: {answer:?}"));
                }
                // It may have arrived all the same.
                Err(e) => return Ok(format!("offered {bid} stroops per operation: {e}")),
            }
        }
    }

    async fn discard(&self, attempt: &Attempt) -> Result<(), Error> {
        self.handed().remove(&attempt.hash);
        self.journal.discard(attempt).await.map_err(Error::Journal)
    }
}
