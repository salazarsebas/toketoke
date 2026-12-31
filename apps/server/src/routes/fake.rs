//! A network with a vault, made up in memory, for tests. It can lose a transaction, have one fail or die, and go
//! back to before everything that is not final yet. A deposit address is its commit.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use toketoke_attestation::Word;
use toketoke_chains::vault::{
    Call, Courier, Deposit, Error, Fate, Guardians, Prepared, Release, Result, Route, Vault, word,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sent {
    #[default]
    Waiting,
    Applied,
    Failed,
    Dead,
}

/// What is in a block that can still be undone, and by which transaction.
enum Fresh {
    Swept(Deposit),
    Released(Release, String),
}

#[derive(Default)]
pub struct Net {
    pub waiting: BTreeMap<Word, u64>,
    /// Addresses that take no coins.
    pub closed: BTreeSet<Word>,
    fresh: Vec<Fresh>,
    deposits: Vec<Deposit>,
    released: BTreeMap<Word, u64>,
    txs: BTreeMap<String, (Call, Sent)>,
    nonce: u64,
    /// Sends that get no transaction into a block.
    pub lose: u32,
    /// Transactions that are in a block and do nothing.
    pub fail: u32,
    /// Transactions that never will be in a block.
    pub die: u32,
    /// The process dies at the next send.
    pub crash: bool,
    /// A transaction gets into a block only when it is sent again.
    pub slow: bool,
    sent_once: BTreeSet<String>,
    /// The network does not say which transaction made a deposit.
    pub nameless: bool,
    /// The vault says that a release would fail.
    pub refuses: bool,
    /// Calls that changed something.
    pub effects: Vec<String>,
}

#[derive(Clone)]
pub struct FakeVault {
    route: Route,
    guardians: Guardians,
    /// The biggest deposit.
    maximum: u64,
    net: Arc<Mutex<Net>>,
}

impl FakeVault {
    pub fn new(route: Route, guardians: Guardians, maximum: u64) -> Self {
        Self {
            route,
            guardians,
            maximum,
            net: Arc::default(),
        }
    }

    pub fn net(&self) -> MutexGuard<'_, Net> {
        self.net.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Coins sent to a deposit address.
    pub fn pay(&self, address: &str, units: u64) {
        let commit = self.parse_address(address).unwrap_or_default();
        *self.net().waiting.entry(commit).or_default() += units;
    }

    /// Nothing can undo what is in blocks by now.
    pub fn finalize(&self) {
        let mut net = self.net();
        for fresh in std::mem::take(&mut net.fresh) {
            match fresh {
                Fresh::Swept(deposit) => net.deposits.push(deposit),
                Fresh::Released(release, _) => {
                    net.released.insert(release.id, release.units);
                }
            }
        }
    }

    /// The blocks that are not final are replaced. Their transactions wait for a block again.
    pub fn rollback(&self) {
        let mut net = self.net();
        for fresh in std::mem::take(&mut net.fresh) {
            let tx = match fresh {
                Fresh::Swept(deposit) => {
                    *net.waiting.entry(deposit.commit).or_default() += deposit.units;
                    deposit.tx
                }
                Fresh::Released(_, tx) => tx,
            };
            if let Some((_, sent)) = net.txs.get_mut(&tx) {
                *sent = Sent::Waiting;
            }
        }
    }
}

impl Net {
    /// Coins leave the vault without a release.
    pub fn steal(&mut self, units: u64) {
        self.released.insert([0xff; 32], units);
    }
}

fn paid(net: &Net, id: &Word) -> bool {
    net.released.contains_key(id)
        || net
            .fresh
            .iter()
            .any(|f| matches!(f, Fresh::Released(r, _) if r.id == *id))
}

fn apply(net: &mut Net, maximum: u64, tx: &str, call: &Call) -> bool {
    match call {
        Call::Sweep { commit, .. } => {
            let waiting = net.waiting.entry(*commit).or_default();
            let units = (*waiting).min(maximum);
            if units == 0 {
                return false;
            }
            *waiting -= units;
            net.nonce += 1;
            net.effects.push(format!("sweep {units}"));
            net.fresh.push(Fresh::Swept(Deposit {
                id: word(net.nonce),
                commit: *commit,
                units,
                tx: tx.into(),
            }));
            true
        }
        Call::Release { release, .. } => {
            if paid(net, &release.id) {
                return false;
            }
            net.effects.push(format!("release {}", release.units));
            net.fresh.push(Fresh::Released(release.clone(), tx.into()));
            true
        }
    }
}

#[async_trait]
impl Vault for FakeVault {
    fn route(&self) -> &Route {
        &self.route
    }

    async fn network(&self) -> Result<Word> {
        Ok(self.route.network)
    }

    fn parse_address(&self, text: &str) -> Option<Word> {
        let bytes = hex::decode(text.strip_prefix("0x")?).ok()?;
        Word::try_from(bytes.as_slice()).ok()
    }

    fn show_address(&self, address: &Word) -> String {
        format!("0x{}", hex::encode(address))
    }

    fn deposit_address(&self, commit: &Word) -> Word {
        *commit
    }

    async fn guardians(&self) -> Result<Guardians> {
        Ok(self.guardians.clone())
    }

    async fn deposit(&self, id: &Word, _: &str) -> Result<Option<Deposit>> {
        Ok(self.net().deposits.iter().find(|d| d.id == *id).cloned())
    }

    async fn accepts(&self, recipient: &Word) -> Result<bool> {
        Ok(!self.net().closed.contains(recipient))
    }

    async fn released(&self, id: &Word) -> Result<bool> {
        Ok(self.net().released.contains_key(id))
    }

    async fn held(&self) -> Result<u64> {
        let net = self.net();
        let taken: u64 = net.deposits.iter().map(|d| d.units).sum();
        Ok(taken.saturating_sub(net.released.values().sum()))
    }

    async fn tip(&self) -> Result<(u64, u64)> {
        Ok((100, 1_700_000_000))
    }

    async fn waiting(&self, commits: &[Word]) -> Result<Vec<u64>> {
        let net = self.net();
        let units = |c| net.waiting.get(c).copied().unwrap_or(0);
        Ok(commits.iter().map(units).collect())
    }

    async fn deposits(
        &self,
        _known: &[(Word, u32)],
        cursor: Option<&str>,
    ) -> Result<(Vec<Deposit>, String)> {
        let net = self.net();
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut new = net.deposits.get(from..).unwrap_or_default().to_vec();
        if net.nameless {
            new.iter_mut().for_each(|d| d.tx.clear());
        }
        Ok((new, net.deposits.len().to_string()))
    }
}

#[async_trait]
impl Courier for FakeVault {
    fn account(&self) -> String {
        "relayer".into()
    }

    async fn funds(&self) -> Result<(u64, u64)> {
        Ok((1_000_000, 1_000))
    }

    async fn prepare(&self, call: &Call) -> Result<Prepared> {
        let mut net = self.net();
        let refused = match call {
            Call::Sweep { commit, .. } => net.waiting.get(commit).copied().unwrap_or(0) == 0,
            Call::Release { release, .. } => net.refuses || paid(&net, &release.id),
        };
        if refused {
            return Err(Error::Refused("the call would fail".into()));
        }
        net.nonce += 1;
        let tx = format!("0x{:064x}", net.nonce);
        net.txs.insert(tx.clone(), (call.clone(), Sent::Waiting));
        Ok(Prepared {
            envelope: tx.clone().into_bytes(),
            tx,
        })
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        let mut net = self.net();
        let crash = std::mem::take(&mut net.crash);
        assert!(!crash, "killed by the test");
        let Some((call, sent)) = net.txs.get(&tx.tx).cloned() else {
            return Ok(Fate::Dead);
        };
        let first = net.slow && net.sent_once.insert(tx.tx.clone());
        let sent = match sent {
            Sent::Waiting if first => return Ok(Fate::Open),
            Sent::Waiting if net.lose > 0 => {
                net.lose -= 1;
                return Ok(Fate::Open);
            }
            Sent::Waiting if net.die > 0 => {
                net.die -= 1;
                Sent::Dead
            }
            Sent::Waiting if net.fail > 0 => {
                net.fail -= 1;
                Sent::Failed
            }
            Sent::Waiting if apply(&mut net, self.maximum, &tx.tx, &call) => Sent::Applied,
            Sent::Waiting => Sent::Failed,
            over => over,
        };
        if let Some(entry) = net.txs.get_mut(&tx.tx) {
            entry.1 = sent;
        }
        Ok(match sent {
            Sent::Applied => Fate::Applied,
            Sent::Failed => Fate::Failed,
            Sent::Dead => Fate::Dead,
            Sent::Waiting => Fate::Open,
        })
    }
}
