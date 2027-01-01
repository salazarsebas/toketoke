//! What a key has signed. It outlives the process, so that a restart never signs a contradiction.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::Policy;

/// The content of an attestation that must never change for one deposit. Set and expiry may.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attested {
    pub recipient: String,
    pub sats: u64,
    pub registry: String,
    pub at: u64,
}

impl Attested {
    fn says_the_same(&self, other: &Attested) -> bool {
        (&self.recipient, self.sats, &self.registry)
            == (&other.recipient, other.sats, &other.registry)
    }
}

/// A withdrawal as it is paid. The id alone is not enough: sources that lie for a while can name the id of somebody
/// else's withdrawal, and what was signed then must not block the real one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Payee {
    pub id: String,
    pub script: String,
    pub sats: u64,
}

/// What a transaction pays, and the outpoints it spends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payment {
    pub payees: Vec<Payee>,
    pub inputs: BTreeSet<String>,
    /// Returns the one deposit it spends to the depositor.
    pub refund: bool,
}

#[derive(Serialize, Deserialize)]
struct Signed {
    at: u64,
    /// What it added to the window of payouts, or to the one of refunds.
    sats: u64,
    payment: Payment,
}

/// Tokens for a deposit of a vault, or a payout from one, as it must never change for one id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transferred {
    /// `G...` or `C...` for tokens, the address on the vault's network in hex for a payout.
    pub recipient: String,
    /// Whose the tokens are, if `recipient` is an account that many share.
    #[serde(default)]
    pub memo: Option<u64>,
    pub units: u64,
    pub at: u64,
}

/// Transactions by txid, with the outpoints that each one spends.
pub type Transactions = BTreeMap<String, BTreeSet<String>>;

#[derive(Default, Serialize, Deserialize)]
struct Content {
    /// By outpoint.
    deposits: BTreeMap<String, Attested>,
    /// Every transaction that pays somebody, by txid.
    transactions: BTreeMap<String, Signed>,
    /// By gateway and id of the deposit.
    #[serde(default)]
    credits: BTreeMap<String, Transferred>,
    /// By gateway and id of the withdrawal.
    #[serde(default)]
    releases: BTreeMap<String, Transferred>,
}

pub struct Journal {
    path: PathBuf,
    content: Content,
}

pub enum Entry {
    Contradiction,
    OverLimit,
    Io(io::Error),
}

impl Journal {
    /// A file that exists and cannot be read stops the guardian: forgetting is what must not happen.
    pub fn open(path: &Path) -> io::Result<Self> {
        let content = match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Content::default(),
            Err(e) => return Err(e),
        };
        Ok(Journal {
            path: path.into(),
            content,
        })
    }

    /// Records an attestation before it is signed. `limit` bounds what is attested within a day and not returned. All
    /// that is attested within a day, returned or not, stays below twice that: a server can claim a refund.
    pub fn attest(&mut self, outpoint: String, new: Attested, limit: u64) -> Result<(), Entry> {
        let Content {
            deposits,
            transactions,
            ..
        } = &mut self.content;
        let mut signed = transactions.values().map(|t| &t.payment);
        // Once this key has signed a transaction that spends it, no tokens may be created for it.
        let spent = signed.any(|p| p.inputs.contains(&outpoint));
        let old = deposits.get(&outpoint);
        if spent || old.is_some_and(|old| !old.says_the_same(&new)) {
            return Err(Entry::Contradiction);
        }
        if old.is_none() {
            let refunds = transactions.values().filter(|t| t.payment.refund);
            let returned: BTreeSet<_> = refunds.flat_map(|t| &t.payment.inputs).collect();
            let since = new.at.saturating_sub(86_400);
            let day = || deposits.iter().filter(|(_, a)| a.at > since);
            let all: u64 = day().map(|(_, a)| a.sats).sum();
            let kept = day().filter(|(outpoint, _)| !returned.contains(outpoint));
            let kept: u64 = kept.map(|(_, a)| a.sats).sum();
            if kept.saturating_add(new.sats) > limit
                || all.saturating_add(new.sats) > limit.saturating_mul(2)
            {
                return Err(Entry::OverLimit);
            }
            deposits.insert(outpoint, new);
        }
        // Also for a known one: it may only be in memory, after a write that failed.
        self.save().map_err(Entry::Io)
    }

    /// Records an attestation for a deposit of a vault before it is signed. `per_day` bounds what one gateway gets
    /// within a day.
    pub fn credit(
        &mut self,
        gateway: &str,
        id: &str,
        new: Transferred,
        per_day: u64,
    ) -> Result<(), Entry> {
        record(&mut self.content.credits, gateway, id, new, per_day)?;
        self.save().map_err(Entry::Io)
    }

    /// The same for a release, before the vault can be made to pay. The set number of the vault is no part of it: after a
    /// change of keys the same release is signed again, and the vault pays each id once.
    pub fn release(
        &mut self,
        gateway: &str,
        id: &str,
        new: Transferred,
        per_day: u64,
    ) -> Result<(), Entry> {
        record(&mut self.content.releases, gateway, id, new, per_day)?;
        self.save().map_err(Entry::Io)
    }

    /// The transactions signed before for a payee of `payment`.
    fn earlier(&self, payment: &Payment) -> Vec<(&String, &Payment)> {
        let payees: BTreeSet<_> = payment.payees.iter().collect();
        let known = self.content.transactions.iter();
        known
            .map(|(txid, t)| (txid, &t.payment))
            .filter(|(_, p)| p.payees.iter().any(|p| payees.contains(p)))
            .collect()
    }

    /// Those that share no coin with `payment`. Bitcoin keeps no list of paid withdrawals: two transactions can both
    /// confirm unless they spend the same coin.
    pub fn apart(&self, payment: &Payment) -> Transactions {
        self.earlier(payment)
            .into_iter()
            .filter(|(_, p)| p.inputs.is_disjoint(&payment.inputs))
            .map(|(txid, p)| (txid.clone(), p.inputs.clone()))
            .collect()
    }

    /// Records a payout before it is signed. `dead` names the earlier transactions that are no obstacle. Payouts have a
    /// limit within `payout_window` seconds, and refunds have the same one for themselves.
    pub fn pay(
        &mut self,
        txid: String,
        payment: Payment,
        dead: &BTreeSet<String>,
        now: u64,
        policy: &Policy,
    ) -> Result<(), Entry> {
        if self.apart(&payment).keys().any(|t| !dead.contains(t)) {
            return Err(Entry::Contradiction);
        }
        // A sweep pays nobody, and a transaction that was signed before has been counted.
        if !payment.payees.is_empty() && !self.content.transactions.contains_key(&txid) {
            let earlier = self.earlier(&payment);
            let counts = |payee: &&Payee| {
                // No tokens are ever created for a deposit above the window, so returning it takes nothing from the
                // reserve. Any other refund may: a co-signer cannot know which deposits became tokens.
                if payment.refund && payee.sats > policy.max_window_sats {
                    return false;
                }
                // Only one of two transactions with a coin in common can confirm, so the second one adds nothing. An
                // earlier one that shares none is said to be dead. That may be a lie, so this one counts on top.
                let known = earlier.iter().filter(|(_, p)| p.payees.contains(payee));
                let mut known = known.peekable();
                known.peek().is_none() || known.any(|(_, p)| p.inputs.is_disjoint(&payment.inputs))
            };
            let sats: u64 = payment.payees.iter().filter(counts).map(|p| p.sats).sum();
            let since = now.saturating_sub(policy.payout_window);
            let recent = self.content.transactions.values();
            let recent = recent.filter(|t| t.payment.refund == payment.refund && t.at > since);
            let recent: u64 = recent.map(|t| t.sats).sum();
            if sats > 0 && recent.saturating_add(sats) > policy.max_window_sats {
                return Err(Entry::OverLimit);
            }
            let signed = Signed {
                at: now,
                sats,
                payment,
            };
            self.content.transactions.insert(txid, signed);
        }
        self.save().map_err(Entry::Io)
    }

    /// Replaces the file in one step, and only returns once it is on disk.
    fn save(&self) -> io::Result<()> {
        let next = self.path.with_extension("new");
        let mut file = fs::File::create(&next)?;
        file.write_all(&serde_json::to_vec(&self.content)?)?;
        file.sync_all()?;
        fs::rename(&next, &self.path)?;
        match self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => fs::File::open(dir)?.sync_all(),
            None => Ok(()),
        }
    }
}

/// Adds what was not signed before. What was signed has to say the same, and counts once.
fn record(
    signed: &mut BTreeMap<String, Transferred>,
    gateway: &str,
    id: &str,
    new: Transferred,
    per_day: u64,
) -> Result<(), Entry> {
    let key = format!("{gateway}/{id}");
    if let Some(old) = signed.get(&key) {
        let says = |t: &Transferred| (t.recipient.clone(), t.memo, t.units);
        return match says(old) == says(&new) {
            true => Ok(()),
            false => Err(Entry::Contradiction),
        };
    }
    let since = new.at.saturating_sub(86_400);
    let day = signed
        .iter()
        .filter(|(key, t)| key.starts_with(gateway) && t.at > since);
    let day = day.fold(new.units, |sum, (_, t)| sum.saturating_add(t.units));
    if day > per_day {
        return Err(Entry::OverLimit);
    }
    signed.insert(key, new);
    Ok(())
}
