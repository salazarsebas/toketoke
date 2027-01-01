//! The escrow and the bridge on Thruput, made up in memory, for tests.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use toketoke_attestation::Word;
use toketoke_chains::thruput::burn_id;

use super::{Bridge, Burn, Deployment, Escrow, Event, Lock};
use crate::chain::fake::{Fake, LEDGER};
use crate::chain::{Call, Result, Thruput};

#[derive(Default)]
pub struct State {
    pub deployment: Option<&'static Deployment>,
    pub locks: BTreeMap<Word, Lock>,
    /// Locks whose tokens were made.
    pub paid: BTreeSet<Word>,
    pub burns: Vec<Burn>,
    pub events: Vec<Event>,
    /// The releases that paid somebody.
    pub releases: Vec<Call>,
    pub released: BTreeSet<Word>,
    /// Unix time.
    pub releases_until: u64,
    /// What the escrow can release. It holds all that was locked and not released.
    pub available: u64,
    /// Who cannot receive.
    pub missing: BTreeSet<String>,
}

impl State {
    pub fn lock(&mut self, id: Word, lock: Lock) {
        self.locks.insert(id, lock);
        self.events.push(Event::Locked { id, tx: [7; 32] });
    }

    fn supply(&self) -> u64 {
        let made = |id: &Word| self.locks.get(id).map_or(0, |l| l.units);
        let made: u64 = self.paid.iter().map(made).sum();
        made.saturating_sub(self.burns.iter().map(|b| b.units).sum())
    }

    fn locked(&self) -> u64 {
        let locked: u64 = self.locks.values().map(|l| l.units).sum();
        let gone = (0u64..).zip(&self.burns);
        let gone = gone.filter(|(n, _)| self.released.contains(&burn_id(*n)));
        locked.saturating_sub(gone.map(|(_, b)| b.units).sum())
    }

    /// Whether it paid. Each id pays once.
    pub fn release(&mut self, call: &Call) -> bool {
        let Call::Release { id, units, .. } = call else {
            return false;
        };
        let paid = *units <= self.available && self.released.insert(*id);
        if paid {
            self.available -= units;
            self.releases.push(call.clone());
            let (fee, tx) = (1_000.max(units / 1_000), [8; 32]);
            self.events.push(Event::Released { id: *id, fee, tx });
        }
        paid
    }
}

#[async_trait]
impl Thruput for Fake {
    fn thruput(&self) -> Option<&Deployment> {
        self.state().thruput.deployment
    }

    fn stellar_network(&self) -> Word {
        [9; 32]
    }

    async fn thruput_checked(&self) -> Result<()> {
        drop(self.step());
        Ok(())
    }

    async fn thruput_bridge(&self) -> Result<Bridge> {
        let s = &self.step().thruput;
        Ok(Bridge {
            height: 100,
            supply: s.supply(),
            available: 40_000_000_000,
            burns: s.burns.len() as u64,
        })
    }

    async fn thruput_escrow(&self) -> Result<Escrow> {
        let s = &self.step().thruput;
        Ok(Escrow {
            ledger: LEDGER,
            locked: s.locked(),
            available: s.available,
            releases_until: s.releases_until,
            ..Escrow::default()
        })
    }

    async fn thruput_events(&self, cursor: Option<&str>) -> Result<(Vec<Event>, String)> {
        let s = &self.step().thruput;
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let new = s.events.get(from..).unwrap_or_default().to_vec();
        Ok((new, s.events.len().to_string()))
    }

    async fn thruput_lock(&self, id: &Word) -> Result<Option<Lock>> {
        Ok(self.step().thruput.locks.get(id).cloned())
    }

    async fn thruput_paid(&self, lock: &Word) -> Result<bool> {
        Ok(self.step().thruput.paid.contains(lock))
    }

    async fn thruput_burned(&self, number: u64) -> Result<Option<Burn>> {
        let number = usize::try_from(number).unwrap_or(usize::MAX);
        Ok(self.step().thruput.burns.get(number).cloned())
    }

    async fn thruput_released(&self, id: &Word) -> Result<bool> {
        Ok(self.step().thruput.released.contains(id))
    }
}
