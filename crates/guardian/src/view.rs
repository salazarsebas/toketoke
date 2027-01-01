//! One source of what the bridge says. A guardian has two of them.

use std::future::Future;

use toketoke_chains::{
    bridge::{
        Books, Bridge, CoinRecord, Config, GuardianSet, IssuerState, Order, Stops, Terms, Vault,
        Withdrawal,
    },
    escrow::{self, Escrow},
    gateway::{self, Gateway},
    stellar::{Http, Rpc, read},
    thruput::{self, Burn},
};

pub type Answer<T> = Result<T, String>;

pub trait Ledger: Send + Sync {
    /// Close time of the newest ledger, in unix seconds.
    fn now(&self) -> impl Future<Output = Answer<u64>> + Send;
    fn config(&self) -> impl Future<Output = Answer<Config>> + Send;
    fn stops(&self) -> impl Future<Output = Answer<Stops>> + Send;
    fn books(&self) -> impl Future<Output = Answer<Books>> + Send;
    fn issuer(&self, issuer: &str) -> impl Future<Output = Answer<IssuerState>> + Send;
    fn current_set(&self, registry: &str) -> impl Future<Output = Answer<u32>> + Send;
    fn guardian_set(
        &self,
        registry: &str,
        version: u32,
    ) -> impl Future<Output = Answer<GuardianSet>> + Send;
    fn vault(&self, version: u32) -> impl Future<Output = Answer<Vault>> + Send;
    fn order(&self, txid: &[u8; 32]) -> impl Future<Output = Answer<Option<Order>>> + Send;
    fn withdrawal(&self, id: &[u8; 32]) -> impl Future<Output = Answer<Option<Withdrawal>>> + Send;
    fn coin(&self, outpoint: &[u8; 36]) -> impl Future<Output = Answer<Option<CoinRecord>>> + Send;
    /// What the address of a credited or refused deposit stands for.
    fn terms(&self, outpoint: &[u8; 36]) -> impl Future<Output = Answer<Option<Terms>>> + Send;
}

/// An RPC server of the Stellar network.
pub struct Live {
    rpc: Rpc<Http>,
    bridge: String,
}

fn said<T>(r: read::Result<T>) -> Answer<T> {
    r.map_err(|e| e.to_string())
}

impl Live {
    pub fn new(url: &str, bridge: &str) -> Self {
        Live {
            rpc: Rpc::new(Http::new(url)),
            bridge: bridge.into(),
        }
    }

    fn bridge(&self) -> Bridge<'_, Http> {
        Bridge {
            rpc: &self.rpc,
            contract: &self.bridge,
        }
    }

    /// The passphrase of the network that the server serves.
    pub async fn passphrase(&self) -> Answer<String> {
        self.rpc.passphrase().await.map_err(|e| e.to_string())
    }
}

impl Ledger for Live {
    async fn now(&self) -> Answer<u64> {
        self.rpc
            .window()
            .await
            .map(|w| w.latest.closed_at)
            .map_err(|e| e.to_string())
    }
    async fn config(&self) -> Answer<Config> {
        said(self.bridge().config().await)
    }
    async fn stops(&self) -> Answer<Stops> {
        said(self.bridge().stops().await)
    }
    async fn books(&self) -> Answer<Books> {
        said(self.bridge().books().await)
    }
    async fn issuer(&self, issuer: &str) -> Answer<IssuerState> {
        said(self.bridge().issuer_state(issuer).await)
    }
    async fn current_set(&self, registry: &str) -> Answer<u32> {
        said(self.bridge().current_set(registry).await)
    }
    async fn guardian_set(&self, registry: &str, version: u32) -> Answer<GuardianSet> {
        said(self.bridge().guardian_set(registry, version).await)
    }
    async fn vault(&self, version: u32) -> Answer<Vault> {
        said(self.bridge().vault(version).await)
    }
    async fn order(&self, txid: &[u8; 32]) -> Answer<Option<Order>> {
        said(self.bridge().order(txid).await)
    }
    async fn withdrawal(&self, id: &[u8; 32]) -> Answer<Option<Withdrawal>> {
        said(self.bridge().withdrawal(id).await)
    }
    async fn coin(&self, outpoint: &[u8; 36]) -> Answer<Option<CoinRecord>> {
        said(self.bridge().coin(outpoint).await)
    }
    async fn terms(&self, outpoint: &[u8; 36]) -> Answer<Option<Terms>> {
        said(self.bridge().terms(outpoint).await)
    }
}

/// One source of what a gateway and its registries say.
pub trait Gate: Send + Sync {
    /// Close time of the newest ledger, in unix seconds.
    fn now(&self) -> impl Future<Output = Answer<u64>> + Send;
    fn config(&self) -> impl Future<Output = Answer<gateway::Config>> + Send;
    fn stops(&self) -> impl Future<Output = Answer<gateway::Stops>> + Send;
    fn withdrawal(
        &self,
        id: &[u8; 32],
    ) -> impl Future<Output = Answer<Option<gateway::Withdrawal>>> + Send;
    fn credited(&self, id: &[u8; 32]) -> impl Future<Output = Answer<bool>> + Send;
    /// Whether `to` can take in so much of the token `token` now.
    fn receives(
        &self,
        token: &str,
        to: &str,
        units: i128,
    ) -> impl Future<Output = Answer<bool>> + Send;
    fn issuer(&self, issuer: &str) -> impl Future<Output = Answer<IssuerState>> + Send;
    fn current_set(&self, registry: &str) -> impl Future<Output = Answer<u32>> + Send;
    fn guardian_set(
        &self,
        registry: &str,
        version: u32,
    ) -> impl Future<Output = Answer<GuardianSet>> + Send;
}

/// An RPC server of the Stellar network, asked about one gateway.
pub struct LiveGate(Live);

impl LiveGate {
    pub fn new(url: &str, gateway: &str) -> Self {
        LiveGate(Live::new(url, gateway))
    }

    fn gateway(&self) -> Gateway<'_, Http> {
        Gateway {
            rpc: &self.0.rpc,
            contract: &self.0.bridge,
        }
    }
}

impl Gate for LiveGate {
    async fn now(&self) -> Answer<u64> {
        self.0.now().await
    }
    async fn config(&self) -> Answer<gateway::Config> {
        said(self.gateway().config().await)
    }
    async fn stops(&self) -> Answer<gateway::Stops> {
        said(self.gateway().stops().await)
    }
    async fn withdrawal(&self, id: &[u8; 32]) -> Answer<Option<gateway::Withdrawal>> {
        said(self.gateway().withdrawal(id).await)
    }
    async fn credited(&self, id: &[u8; 32]) -> Answer<bool> {
        said(self.gateway().credited(id).await)
    }
    async fn receives(&self, token: &str, to: &str, units: i128) -> Answer<bool> {
        said(self.gateway().receives(token, to, units).await)
    }
    async fn issuer(&self, issuer: &str) -> Answer<IssuerState> {
        self.0.issuer(issuer).await
    }
    async fn current_set(&self, registry: &str) -> Answer<u32> {
        self.0.current_set(registry).await
    }
    async fn guardian_set(&self, registry: &str, version: u32) -> Answer<GuardianSet> {
        self.0.guardian_set(registry, version).await
    }
}

/// One source of what the escrow for Thruput and its registries say.
pub trait Hold: Send + Sync {
    /// Close time of the newest ledger, in unix seconds.
    fn now(&self) -> impl Future<Output = Answer<u64>> + Send;
    fn config(&self) -> impl Future<Output = Answer<escrow::Config>> + Send;
    fn stops(&self) -> impl Future<Output = Answer<escrow::Stops>> + Send;
    fn state(&self) -> impl Future<Output = Answer<escrow::State>> + Send;
    fn released(&self, id: &[u8; 32]) -> impl Future<Output = Answer<bool>> + Send;
    fn current_set(&self, registry: &str) -> impl Future<Output = Answer<u32>> + Send;
    fn guardian_set(
        &self,
        registry: &str,
        version: u32,
    ) -> impl Future<Output = Answer<GuardianSet>> + Send;
}

/// An RPC server of the Stellar network, asked about one escrow.
pub struct LiveHold(Live);

impl LiveHold {
    pub fn new(url: &str, escrow: &str) -> Self {
        LiveHold(Live::new(url, escrow))
    }

    fn escrow(&self) -> Escrow<'_, Http> {
        Escrow {
            rpc: &self.0.rpc,
            contract: &self.0.bridge,
        }
    }
}

impl Hold for LiveHold {
    async fn now(&self) -> Answer<u64> {
        self.0.now().await
    }
    async fn config(&self) -> Answer<escrow::Config> {
        said(self.escrow().config().await)
    }
    async fn stops(&self) -> Answer<escrow::Stops> {
        said(self.escrow().stops().await)
    }
    async fn state(&self) -> Answer<escrow::State> {
        said(self.escrow().state().await).map(|(_, state)| state)
    }
    async fn released(&self, id: &[u8; 32]) -> Answer<bool> {
        said(self.escrow().released(id).await)
    }
    async fn current_set(&self, registry: &str) -> Answer<u32> {
        self.0.current_set(registry).await
    }
    async fn guardian_set(&self, registry: &str, version: u32) -> Answer<GuardianSet> {
        self.0.guardian_set(registry, version).await
    }
}

/// One source of what our contract on Thruput says.
pub trait Burns: Send + Sync {
    fn network(&self) -> impl Future<Output = Answer<[u8; 32]>> + Send;
    /// The id of the escrow that pays.
    fn escrow(&self) -> impl Future<Output = Answer<[u8; 32]>> + Send;
    fn burned(&self, number: u64) -> impl Future<Output = Answer<Option<Burn>>> + Send;
    /// How many burns there are.
    fn burns(&self) -> impl Future<Output = Answer<u64>> + Send;
    /// The tokens that exist.
    fn supply(&self) -> impl Future<Output = Answer<i128>> + Send;
}

impl Burns for thruput::Bridge {
    async fn network(&self) -> Answer<[u8; 32]> {
        self.network().await.map_err(|e| e.to_string())
    }
    async fn escrow(&self) -> Answer<[u8; 32]> {
        let settings = self.settings().await;
        settings.map(|s| s.escrow).map_err(|e| e.to_string())
    }
    async fn burned(&self, number: u64) -> Answer<Option<Burn>> {
        self.burned(number).await.map_err(|e| e.to_string())
    }
    async fn burns(&self) -> Answer<u64> {
        self.burns().await.map_err(|e| e.to_string())
    }
    async fn supply(&self) -> Answer<i128> {
        self.supply().await.map_err(|e| e.to_string())
    }
}
