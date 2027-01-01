//! Ethereum, Solana and Starknet. A route is one vault on such a network and its gateway on Stellar, as the
//! deployment file names them. Its worker is one pass, in the style of `work`.

use std::sync::Arc;

use anyhow::Context;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use toketoke_attestation::Word;
use toketoke_bitcoin::script::Party;
use toketoke_chains::vault::{self, Courier, Group, Groups, Guardian, Kind};
use tokio::sync::OnceCell;

use crate::model::STELLAR_DECIMALS;

pub mod api;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod relay;
mod tx;
pub mod work;

/// One entry of `routes` in the deployment file. Rules are units, written as text.
#[derive(Debug, Clone, Deserialize)]
pub struct Deployment {
    pub asset: String,
    pub kind: Kind,
    pub chain: String,
    pub chain_name: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u32,
    pub network: String,
    pub vault: String,
    pub vault_address: String,
    pub coin: String,
    pub start: u64,
    pub explorer: Option<String>,
    pub contracts: Contracts,
    pub token_asset: String,
    pub guardians: Names,
    pub rules: Rules,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Contracts {
    pub gateway: String,
    pub issuer: String,
    pub token: String,
    pub operators: String,
    pub cosigners: String,
}

/// The keys of the vault, hex.
#[derive(Debug, Clone, Deserialize)]
pub struct Names {
    pub operators: Vec<String>,
    pub operator_quorum: usize,
    pub cosigners: Vec<String>,
    pub cosigner_quorum: usize,
    /// Who may name new guardians when these are gone.
    pub recovery: Vec<String>,
    pub recovery_quorum: usize,
}

/// What the vault and the gateway were made with. The smallest fees and the vault's times can be read from them, and
/// what is read counts.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Rules {
    #[serde(deserialize_with = "number")]
    pub minimum: u64,
    #[serde(deserialize_with = "number")]
    pub maximum: u64,
    #[serde(deserialize_with = "number")]
    pub burst: u64,
    #[serde(deserialize_with = "number")]
    pub per_day: u64,
    #[serde(deserialize_with = "number")]
    pub fee_min_in: u64,
    #[serde(deserialize_with = "number")]
    pub fee_min_out: u64,
    #[serde(deserialize_with = "number")]
    pub fee_ceiling: u64,
    #[serde(deserialize_with = "number")]
    pub fee_delay: u64,
    #[serde(deserialize_with = "number")]
    pub fee_ppm: u64,
    #[serde(deserialize_with = "number")]
    pub withdrawal_minimum: u64,
    #[serde(deserialize_with = "number")]
    pub quiet: u64,
    #[serde(deserialize_with = "number")]
    pub delay: u64,
}

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    String::deserialize(d)?
        .parse()
        .map_err(serde::de::Error::custom)
}

impl Rules {
    /// What the gateway keeps of `units`. `least` is the smallest fee of the direction, as the gateway has it.
    pub fn fee(&self, units: u64, least: u64) -> u64 {
        let rate = u128::from(units) * u128::from(self.fee_ppm) / 1_000_000;
        least.max(u64::try_from(rate).unwrap_or(u64::MAX))
    }

    /// The smallest request whose payout after the fee still reaches the smallest payout.
    pub fn smallest_withdrawal(&self, least: u64) -> u64 {
        let floor = self.withdrawal_minimum;
        let mut request = floor.saturating_add(self.fee(floor, least));
        while request - self.fee(request, least).min(request) < floor && request < u64::MAX {
            request += 1;
        }
        request
    }
}

/// The smallest fee for what arrives on Stellar and for what leaves it, in units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Least {
    pub min_in: u64,
    pub min_out: u64,
}

impl Least {
    pub fn of(self, deposit: bool) -> u64 {
        match deposit {
            true => self.min_in,
            false => self.min_out,
        }
    }
}

/// `next` is charged from `from` on, and is the same as `current` when nothing is announced.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct FeePlan {
    pub current: Least,
    pub next: Least,
    pub from: u64,
}

impl FeePlan {
    /// What is charged at `time`.
    pub fn at(&self, time: u64, deposit: bool) -> u64 {
        if time >= self.from {
            self.next.of(deposit)
        } else {
            self.current.of(deposit)
        }
    }

    /// The most that is charged between `now` and `until`, which is what somebody is told before they send.
    pub fn most(&self, now: u64, until: u64, deposit: bool) -> u64 {
        self.at(now, deposit).max(self.at(until, deposit))
    }

    /// An announced change that has not happened yet.
    pub fn announced(&self, now: u64, deposit: bool) -> Option<(u64, u64)> {
        (now < self.from && self.next.of(deposit) != self.current.of(deposit))
            .then(|| (self.next.of(deposit), self.from))
    }
}

/// What the vault says about its keys.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Keys {
    pub set: u32,
    /// The current groups as the vault encodes them, hex.
    pub groups: String,
    pub pending: Option<Pending>,
    pub active: u64,
    pub quiet: u64,
    pub delay: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub groups: String,
    pub since: u64,
    pub recovery: bool,
}

impl Keys {
    pub fn new(keys: &vault::Keys) -> Self {
        let encode = |g: &Groups| hex::encode(g.encode().unwrap_or_default());
        Self {
            set: keys.guardians.set,
            groups: encode(&keys.guardians.groups),
            pending: keys.pending.as_ref().map(|p| Pending {
                groups: encode(&p.groups),
                since: p.since,
                recovery: p.recovery,
            }),
            active: keys.active,
            quiet: keys.quiet,
            delay: keys.delay,
        }
    }

    pub fn groups(&self) -> Option<Groups> {
        Groups::decode(&hex::decode(&self.groups).ok()?)
    }

    /// A pending change that changes something. Naming the current groups again is only a sign of life.
    pub fn change(&self) -> Option<&Pending> {
        self.pending
            .as_ref()
            .filter(|p| p.recovery || p.groups != self.groups)
    }
}

/// The last reading of a route, under `route:<asset>` in `snapshots`. Amounts are units.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    /// The block of the route's own network.
    pub height: u64,
    pub time: u64,
    /// The ledger of Stellar in which `issued` was read.
    #[serde(default)]
    pub ledger: u64,
    pub held: u64,
    pub issued: u64,
    /// In the vault, and the tokens are still to come.
    pub coming: u64,
    /// Tokens are gone, and the coins still in the vault.
    pub leaving: u64,
    pub available: u64,
    pub remaining: u64,
    pub credits_stopped: bool,
    pub withdrawals_until: u64,
    /// Our account's balance and what it should have, in millionths of the network's coin.
    pub funds: u64,
    pub funds_needed: u64,
    pub operators: Current,
    pub cosigners: Current,
    /// None until the vault was read.
    #[serde(default)]
    pub keys: Option<Keys>,
    #[serde(default)]
    pub fees: Option<FeePlan>,
}

/// The set a registry uses now.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Current {
    pub set: u32,
    pub threshold: u32,
}

pub struct Route {
    pub deployment: Deployment,
    pub courier: Box<dyn Courier>,
    /// The groups that the deployment names for a new vault.
    named: [Group; 3],
    checked: OnceCell<()>,
}

pub(crate) fn word(text: &str) -> anyhow::Result<Word> {
    let bytes = hex::decode(text).context("not hex")?;
    Word::try_from(bytes.as_slice()).context("not 32 bytes")
}

fn names(list: &[String]) -> anyhow::Result<Vec<Guardian>> {
    list.iter()
        .map(|name| {
            let bytes = hex::decode(name).context("a guardian is not hex")?;
            Guardian::try_from(bytes.as_slice()).context("a guardian is not 20 bytes")
        })
        .collect()
}

/// The 32 bytes of a `G...` or `C...` address, as a deposit address commits to it.
pub fn party(address: &str) -> Option<Party> {
    match stellar_strkey::Strkey::from_string(address).ok()? {
        stellar_strkey::Strkey::PublicKeyEd25519(key) => Some(Party::Account(key.0)),
        stellar_strkey::Strkey::Contract(id) => Some(Party::Contract(id.0)),
        _ => None,
    }
}

/// What the deployment file says a vault and its gateway are. `stellar` is the id of the Stellar network.
pub fn vault_route(d: &Deployment, stellar: Word) -> anyhow::Result<vault::Route> {
    let gateway = stellar_strkey::Contract::from_string(&d.contracts.gateway)
        .ok()
        .context("the gateway is not a contract address")?;
    Ok(vault::Route {
        stellar,
        gateway: gateway.0,
        network: word(&d.network).context("network")?,
        vault: word(&d.vault).context("vault")?,
        coin: hex::decode(&d.coin).context("coin")?,
    })
}

impl Route {
    pub fn new(deployment: Deployment, courier: Box<dyn Courier>) -> anyhow::Result<Self> {
        anyhow::ensure!(
            deployment.decimals >= STELLAR_DECIMALS,
            "{} has fewer decimals than its token",
            deployment.asset
        );
        let g = &deployment.guardians;
        let group = |list: &[String], quorum: usize| -> anyhow::Result<Group> {
            Ok(Group {
                names: names(list)?,
                quorum: u8::try_from(quorum).context("a quorum is too large")?,
            })
        };
        let named = [
            group(&g.operators, g.operator_quorum)?,
            group(&g.cosigners, g.cosigner_quorum)?,
            group(&g.recovery, g.recovery_quorum)?,
        ];
        Ok(Self {
            deployment,
            courier,
            named,
            checked: OnceCell::new(),
        })
    }

    /// Opens the server of the network, with our account there.
    pub fn open(
        deployment: Deployment,
        stellar: Word,
        url: &str,
        key: [u8; 32],
    ) -> anyhow::Result<Self> {
        let route = vault_route(&deployment, stellar)?;
        let courier = vault::open(deployment.kind, url, route, deployment.start, Some(key))?;
        Self::new(deployment, courier)
    }

    pub fn asset(&self) -> &str {
        &self.deployment.asset
    }

    /// The page of a transaction, where the deployment names an explorer. A query of its address stays at the end.
    pub fn explorer(&self, tx: &str) -> Option<String> {
        let explorer = self.deployment.explorer.as_deref()?;
        let (base, query) = explorer.split_once('?').unwrap_or((explorer, ""));
        let base = base.trim_end_matches('/');
        let mark = if query.is_empty() { "" } else { "?" };
        Some(format!("{base}/tx/{tx}{mark}{query}"))
    }

    /// Before anything is done for a route: the server serves the right network, and a vault whose guardians never
    /// changed has those the deployment file names. Later ones are what the vault says. Asked until it was true once.
    pub async fn checked(&self) -> anyhow::Result<()> {
        self.checked
            .get_or_try_init(|| async {
                let network = self.courier.network().await?;
                anyhow::ensure!(
                    network == self.courier.route().network,
                    "{}: the server serves another network",
                    self.asset()
                );
                let guardians = self.courier.guardians().await?;
                let groups = &guardians.groups;
                anyhow::ensure!(
                    guardians.set != 1
                        || [&groups.operators, &groups.cosigners, &groups.recovery]
                            == [&self.named[0], &self.named[1], &self.named[2]],
                    "{}: the vault has other guardians than the deployment names",
                    self.asset()
                );
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Units as an amount in the decimals of the chain they are on.
    pub fn amount(&self, units: u64, decimals: u32) -> Value {
        let n = u128::from(units).saturating_mul(factor(decimals));
        json!({ "units": n.to_string(), "decimals": decimals })
    }

    /// The smallest units of the chain in one unit.
    pub fn factor(&self) -> u128 {
        factor(self.deployment.decimals)
    }
}

fn factor(decimals: u32) -> u128 {
    10u128.saturating_pow(decimals.saturating_sub(STELLAR_DECIMALS))
}

pub fn find<'a>(routes: &'a [Arc<Route>], asset: &str) -> Option<&'a Arc<Route>> {
    routes.iter().find(|r| r.asset() == asset)
}
