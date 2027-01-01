//! The contracts on Stellar of the routes: one gateway, two registries and an issuer each.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use stellar_xdr::ScVal;
use toketoke_chains::bridge::{self, IssuerState};
use toketoke_chains::gateway::{self, Gateway};
use toketoke_chains::scval::FromScVal;
use toketoke_chains::stellar::{Http, read::read, rpc};
use tokio::sync::Mutex;

use super::{EVENTS_PER_PAGE, Live, entry, from_read, refused, unreachable};
use crate::chain::{
    AccountState, Attestation, Burned, Call, GatewayEvent, Gateways, GuardianSet, Issuer, Result,
    Stops,
};
use crate::routes::{Current, FeePlan, Least, Route};

/// A set of guardians lasts for months, and every pass of every route wants to know it.
const SETS: Duration = Duration::from_secs(60);

/// What contracts said that seldom or never changes, by contract.
pub(super) struct Remembered<T>(Mutex<HashMap<String, (Instant, T)>>);

impl<T> Default for Remembered<T> {
    fn default() -> Self {
        Remembered(Mutex::default())
    }
}

impl<T: Copy> Remembered<T> {
    /// What the contract said at most `age` ago, or what it says now.
    async fn or(
        &self,
        contract: &str,
        age: Duration,
        ask: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        if let Some((at, said)) = self.0.lock().await.get(contract)
            && at.elapsed() < age
        {
            return Ok(*said);
        }
        let said = ask.await?;
        let now = (Instant::now(), said);
        self.0.lock().await.insert(contract.to_owned(), now);
        Ok(said)
    }
}

pub(super) fn attestation(a: &Attestation) -> Result<ScVal> {
    bridge::attestation(a.guardian_set, a.expiry, &a.signatures).map_err(refused)
}

pub(super) fn units(n: i128) -> u64 {
    u64::try_from(n.max(0)).unwrap_or(u64::MAX)
}

pub(super) fn plan(plan: &gateway::FeePlan) -> FeePlan {
    let least = |f: &gateway::Fees| Least {
        min_in: units(f.min_in),
        min_out: units(f.min_out),
    };
    FeePlan {
        current: least(&plan.current),
        next: least(&plan.next),
        from: plan.from,
    }
}

impl Live {
    fn gateway<'a>(&'a self, contract: &'a str) -> Gateway<'a, Http> {
        Gateway {
            rpc: &self.rpc,
            contract,
        }
    }

    /// Nothing to do when somebody else had the tokens created already.
    pub(super) async fn route_credit(
        &self,
        call: &Call,
    ) -> Result<Option<(String, &'static str, Vec<ScVal>)>> {
        let Call::RouteCredit {
            gateway,
            id,
            to,
            memo,
            units,
            operators,
            cosigners,
        } = call
        else {
            return Ok(None);
        };
        if self.gateway_credited(gateway, id).await? {
            return Ok(None);
        }
        let args = gateway::credit_args(
            id,
            to,
            *memo,
            i128::from(*units),
            attestation(operators)?,
            attestation(cosigners)?,
        )
        .map_err(refused)?;
        Ok(Some((gateway.clone(), "credit", args)))
    }
}

#[async_trait]
impl Gateways for Live {
    fn routes(&self) -> &[Arc<Route>] {
        &self.routes
    }

    async fn gateway_events(
        &self,
        contract: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<GatewayEvent>, String)> {
        let since = match cursor {
            Some(c) => rpc::Since::Cursor(c),
            None => rpc::Since::Ledger(self.first_events_ledger().await?),
        };
        let page = self
            .rpc
            .events(&[contract.to_owned()], since, EVENTS_PER_PAGE)
            .await
            .map_err(unreachable)?;
        let mut found = Vec::new();
        for e in &page.events {
            let tx: [u8; 32] = hex::decode(&e.tx_hash)
                .ok()
                .and_then(|b| b.try_into().ok())
                .unwrap_or_default();
            match gateway::event(e).map_err(unreachable)? {
                gateway::GatewayEvent::Credited { id, fee, .. } => {
                    let fee = units(fee);
                    found.push(GatewayEvent::Credited { id, fee, tx });
                }
                gateway::GatewayEvent::Withdrawn { id, .. } => {
                    found.push(GatewayEvent::Withdrawn { id, tx });
                }
                gateway::GatewayEvent::Other(_) => {}
            }
        }
        let next = page.cursor.or_else(|| cursor.map(str::to_owned));
        Ok((
            found,
            next.ok_or_else(|| unreachable("the RPC gave no cursor"))?,
        ))
    }

    async fn gateway_credited(&self, contract: &str, id: &[u8; 32]) -> Result<bool> {
        self.gateway(contract).credited(id).await.map_err(from_read)
    }

    async fn gateway_withdrawal(&self, contract: &str, id: &[u8; 32]) -> Result<Option<Burned>> {
        let found = self.gateway(contract).withdrawal(id).await;
        Ok(found.map_err(from_read)?.map(|w| Burned {
            owner: w.owner,
            units: units(w.units),
            fee: units(w.fee),
            recipient: w.recipient,
        }))
    }

    async fn gateway_stops(&self, contract: &str) -> Result<Stops> {
        let stops = self.gateway(contract).stops().await.map_err(from_read)?;
        Ok(Stops {
            credits: stops.credits,
            withdrawals_until: stops.withdrawals_until,
        })
    }

    async fn gateway_fees(&self, contract: &str) -> Result<FeePlan> {
        let plan = self.gateway(contract).fees().await.map_err(from_read)?;
        Ok(self::plan(&plan))
    }

    async fn current_set(&self, registry: &str) -> Result<Current> {
        let ask = async {
            let set = self.views().current_set(registry).await;
            let set = set.map_err(from_read)?;
            let threshold = self.guardian_set(registry, set).await?.threshold;
            Ok(Current { set, threshold })
        };
        self.sets.or(registry, SETS, ask).await
    }

    async fn guardian_set(&self, registry: &str, version: u32) -> Result<GuardianSet> {
        let set = self.views().guardian_set(registry, version).await;
        set.map_err(from_read).map(|set| GuardianSet {
            keys: set.keys,
            threshold: set.threshold,
            revoked: set.revoked,
        })
    }

    async fn issuer(&self, issuer: &str) -> Result<Issuer> {
        let ask = async { entry(&self.ask(issuer, "rules", vec![]).await?, "ceiling") };
        // Its rules are set when it is made, and nothing can change them.
        let ceiling: i128 = self.ceilings.or(issuer, Duration::MAX, ask).await?;
        let state = read(&self.rpc, issuer, "state", vec![]).await;
        let (ledger, state) = state.map_err(from_read)?;
        let state = IssuerState::from_scval(&state).map_err(unreachable)?;
        Ok(Issuer {
            ledger: u64::from(ledger),
            issued: units(state.issued),
            available: units(state.available),
            remaining: units(ceiling - state.issued),
        })
    }

    async fn holder(&self, address: &str, asset: &str) -> Result<AccountState> {
        self.holder_of(address, asset).await
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Remembered, unreachable};

    #[tokio::test]
    async fn a_contract_is_asked_again_only_when_its_answer_is_too_old() {
        let sets = Remembered::default();
        let failed = async { Err(unreachable("no answer")) };
        assert!(sets.or("a", Duration::MAX, failed).await.is_err());
        // A failure is not an answer.
        assert_eq!(
            sets.or("a", Duration::MAX, async { Ok(1) }).await.ok(),
            Some(1)
        );
        assert_eq!(
            sets.or("a", Duration::MAX, async { Ok(2) }).await.ok(),
            Some(1)
        );
        assert_eq!(
            sets.or("b", Duration::MAX, async { Ok(3) }).await.ok(),
            Some(3)
        );
        assert_eq!(
            sets.or("a", Duration::ZERO, async { Ok(4) }).await.ok(),
            Some(4)
        );
    }
}
