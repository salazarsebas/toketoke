//! The contracts on Stellar of the routes: one gateway, two registries and an issuer each.

use std::sync::Arc;

use async_trait::async_trait;
use stellar_xdr::ScVal;
use toketoke_chains::bridge;
use toketoke_chains::gateway::{self, Gateway};
use toketoke_chains::stellar::{Http, rpc};

use super::{EVENTS_PER_PAGE, Live, entry, from_read, refused, unreachable};
use crate::chain::{
    AccountState, Attestation, Burned, Call, GatewayEvent, Gateways, GuardianSet, Issuer, Result,
    Stops,
};
use crate::routes::Route;

fn attestation(a: &Attestation) -> Result<ScVal> {
    bridge::attestation(a.guardian_set, a.expiry, &a.signatures).map_err(refused)
}

fn units(n: i128) -> u64 {
    u64::try_from(n.max(0)).unwrap_or(u64::MAX)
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
                gateway::GatewayEvent::Credited { id, .. } => {
                    found.push(GatewayEvent::Credited { id, tx });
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

    async fn current_set(&self, registry: &str) -> Result<u32> {
        self.views().current_set(registry).await.map_err(from_read)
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
        let views = self.views();
        let (state, rules) = tokio::try_join!(
            async { views.issuer_state(issuer).await.map_err(from_read) },
            self.ask(issuer, "rules", vec![]),
        )?;
        let ceiling: i128 = entry(&rules, "ceiling")?;
        Ok(Issuer {
            issued: units(state.issued),
            available: units(state.available),
            remaining: units(ceiling - state.issued),
        })
    }

    async fn holder(&self, address: &str, asset: &str) -> Result<AccountState> {
        self.holder_of(address, asset).await
    }
}
