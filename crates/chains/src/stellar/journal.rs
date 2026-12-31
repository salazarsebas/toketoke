//! Where attempts are stored before they are sent. The server keeps them in its database.

use std::{collections::HashMap, future::Future, sync::Mutex};

use super::rules::Attempt;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// Names a step for good, for example `credit:<txid>:<vout>`. Whoever works on it, before or after a crash, has to
/// arrive at the same name.
pub type StepId = String;

#[derive(Clone, Debug, Default)]
pub struct History {
    /// Attempts that may still take effect, or did and nobody wrote it down yet.
    pub open: Vec<Attempt>,
    /// All there have been, with those that are over.
    pub count: u16,
    /// When the last one was built.
    pub last_built_at: u64,
}

pub trait Journal: Send + Sync {
    fn history(&self, step: &str) -> impl Future<Output = Result<History, Error>> + Send;

    /// Stores attempt `number` for good. False if the step already has one with that number: then somebody else is at
    /// work, and this attempt must not be sent.
    fn store(
        &self,
        step: &str,
        number: u16,
        attempt: &Attempt,
    ) -> impl Future<Output = Result<bool, Error>> + Send;

    /// Notes that an attempt can never take effect. Never call it for one that did.
    fn discard(&self, attempt: &Attempt) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Keeps attempts in memory: for tools and tests. A restart forgets them.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<StepId, History>>);

impl Journal for Memory {
    async fn history(&self, step: &str) -> Result<History, Error> {
        let steps = self.0.lock().map_err(|_| "poisoned")?;
        Ok(steps.get(step).cloned().unwrap_or_default())
    }

    async fn store(&self, step: &str, number: u16, attempt: &Attempt) -> Result<bool, Error> {
        let mut steps = self.0.lock().map_err(|_| "poisoned")?;
        let history = steps.entry(step.into()).or_default();
        if history.count >= number {
            return Ok(false);
        }
        history.count = number;
        history.last_built_at = attempt.built_at;
        history.open.push(attempt.clone());
        Ok(true)
    }

    async fn discard(&self, attempt: &Attempt) -> Result<(), Error> {
        let mut steps = self.0.lock().map_err(|_| "poisoned")?;
        for history in steps.values_mut() {
            history.open.retain(|a| a.hash != attempt.hash);
        }
        Ok(())
    }
}
