//! The escrow for Thruput on Stellar, and our contract on that network.

use anyhow::Context;
use async_trait::async_trait;
use stellar_xdr::ScVal;
use toketoke_attestation::Word;
use toketoke_chains::escrow::{self, Escrow as Contract, EscrowEvent};
use toketoke_chains::stellar::{Http, rpc};
use toketoke_chains::thruput::{self as chain, Route};
use tokio::sync::OnceCell;

use super::gateway::{attestation, plan, units};
use super::{EVENTS_PER_PAGE, Live, contract_id, from_read, refused, unreachable};
use crate::chain::{Call, ChainError, Result, Thruput};
use crate::thruput::{Bridge, Burn, Deployment, Escrow, Event, Lock};

/// The deployment, and the one server of Thruput that we ask. Guardians ask their own.
pub(super) struct Reached {
    deployment: Deployment,
    route: Route,
    bridge: chain::Bridge,
    checked: OnceCell<()>,
}

impl Reached {
    pub fn new(deployment: Deployment, stellar: Word, url: &str) -> anyhow::Result<Self> {
        let route = deployment.route(stellar).context("thruput")?;
        Ok(Self {
            bridge: chain::Bridge::new(url, &route.bridge)?,
            route,
            deployment,
            checked: OnceCell::new(),
        })
    }
}

fn from_thruput(e: toketoke_chains::vault::Error) -> ChainError {
    match e {
        toketoke_chains::vault::Error::Unreachable(e) => ChainError::Unreachable(e),
        toketoke_chains::vault::Error::Refused(e) => ChainError::Refused(e),
    }
}

impl Live {
    fn there(&self) -> Result<&Reached> {
        let served = self.thruput.as_ref();
        served.ok_or_else(|| refused("Thruput is not served here"))
    }

    fn escrow(&self) -> Result<Contract<'_, Http>> {
        Ok(Contract {
            rpc: &self.rpc,
            contract: &self.there()?.deployment.contracts.escrow,
        })
    }

    /// Nothing to do when somebody else had the escrow pay already.
    pub(super) async fn release(
        &self,
        call: &Call,
    ) -> Result<Option<(String, &'static str, Vec<ScVal>)>> {
        let Call::Release {
            escrow,
            id,
            to,
            units,
            operators,
            cosigners,
        } = call
        else {
            return Ok(None);
        };
        if self.thruput_released(id).await? {
            return Ok(None);
        }
        let (operators, cosigners) = (attestation(operators)?, attestation(cosigners)?);
        let args = escrow::release_args(id, to, i128::from(*units), operators, cosigners);
        Ok(Some((escrow.clone(), "release", args.map_err(refused)?)))
    }
}

#[async_trait]
impl Thruput for Live {
    fn thruput(&self) -> Option<&Deployment> {
        self.thruput.as_ref().map(|t| &t.deployment)
    }

    fn stellar_network(&self) -> Word {
        self.network.0
    }

    async fn thruput_checked(&self) -> Result<()> {
        let t = self.there()?;
        t.checked
            .get_or_try_init(|| async {
                if t.bridge.network().await.map_err(from_thruput)? != t.route.network {
                    return Err(refused("the server of Thruput serves another network"));
                }
                let bridge = t.bridge.settings().await.map_err(from_thruput)?;
                let config = self.escrow()?.config().await.map_err(from_read)?;
                let ours = contract_id(&t.deployment.contracts.escrow)?;
                let named = (config.network, config.thruput, config.asset);
                if bridge.escrow != ours
                    || named != (t.route.network, t.route.bridge, t.route.asset())
                {
                    return Err(refused("the escrow and its contract on Thruput do not fit"));
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    async fn thruput_bridge(&self) -> Result<Bridge> {
        let b = &self.there()?.bridge;
        let (height, supply, available, burns) =
            tokio::try_join!(b.height(), b.supply(), b.available(), b.burns())
                .map_err(from_thruput)?;
        Ok(Bridge {
            height,
            supply: units(supply),
            available: units(available),
            burns,
        })
    }

    async fn thruput_escrow(&self) -> Result<Escrow> {
        let escrow = self.escrow()?;
        let ((ledger, state), available, stops, fees) = tokio::try_join!(
            escrow.state(),
            escrow.available(),
            escrow.stops(),
            escrow.fees()
        )
        .map_err(from_read)?;
        Ok(Escrow {
            ledger: u64::from(ledger),
            locked: units(state.locked),
            available: units(available),
            locks_stopped: stops.locks,
            releases_until: stops.releases_until,
            fees: plan(&fees),
        })
    }

    async fn thruput_events(&self, cursor: Option<&str>) -> Result<(Vec<Event>, String)> {
        let d = &self.there()?.deployment;
        let since = match cursor {
            Some(c) => rpc::Since::Cursor(c),
            // All there is, or as far back as the server remembers.
            None => {
                let window = self.rpc.window().await.map_err(unreachable)?;
                let oldest = window.oldest.sequence + 10;
                rpc::Since::Ledger(d.start.stellar.max(oldest))
            }
        };
        let contracts = [d.contracts.escrow.clone()];
        let page = self.rpc.events(&contracts, since, EVENTS_PER_PAGE).await;
        let page = page.map_err(unreachable)?;
        let mut found = Vec::new();
        for e in &page.events {
            let tx = hex::decode(&e.tx_hash).unwrap_or_default();
            let tx = crate::model::bytes32(&tx);
            match escrow::event(e).map_err(unreachable)? {
                EscrowEvent::Locked { id } => found.push(Event::Locked { id, tx }),
                EscrowEvent::Released { id, fee } => {
                    let fee = units(fee);
                    found.push(Event::Released { id, fee, tx });
                }
                EscrowEvent::Other(_) => {}
            }
        }
        let next = page.cursor.or_else(|| cursor.map(str::to_owned));
        let next = next.ok_or_else(|| unreachable("the RPC gave no cursor"))?;
        Ok((found, next))
    }

    async fn thruput_lock(&self, id: &Word) -> Result<Option<Lock>> {
        let lock = self.escrow()?.locked(id).await.map_err(from_read)?;
        Ok(lock.map(|l| Lock {
            owner: l.owner,
            recipient: l.recipient,
            units: units(l.units),
            fee: units(l.fee),
            at: l.at,
        }))
    }

    async fn thruput_paid(&self, lock: &Word) -> Result<bool> {
        let bridge = &self.there()?.bridge;
        bridge.paid(lock).await.map_err(from_thruput)
    }

    async fn thruput_burned(&self, number: u64) -> Result<Option<Burn>> {
        let bridge = &self.there()?.bridge;
        let burn = bridge.burned(number).await.map_err(from_thruput)?;
        Ok(burn.map(|b| Burn {
            owner: b.owner,
            recipient: b.recipient.to_string(),
            units: units(b.units),
            at: b.at,
        }))
    }

    async fn thruput_released(&self, id: &Word) -> Result<bool> {
        let escrow = self.escrow()?;
        escrow.released(id).await.map_err(from_read)
    }
}
