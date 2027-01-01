//! The chains, through `toketoke-chains`: Stellar RPC for the contracts, Esplora or a node for Bitcoin.

use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use async_trait::async_trait;
use bitcoin::BlockHash;
use bitcoin::hashes::Hash;
use bitcoin::secp256k1::SecretKey;
use bitcoin::{
    Address, Network as BitcoinNetwork, OutPoint, ScriptBuf, Transaction, Txid as BitcoinTxid,
};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use stellar_xdr::{
    AccountId, AlphaNum4, AlphaNum12, AssetCode4, AssetCode12, LedgerKey, LedgerKeyAccount,
    LedgerKeyTrustLine, Limits, ScVal, TrustLineAsset, WriteXdr,
};
use toketoke_attestation as attest;
use toketoke_bitcoin::script::{self, Group, Locks};
use toketoke_chains::bridge::{
    self, BridgeEvent, CoinState, Config, Stage as ContractStage, Status,
};
use toketoke_chains::btc::{self, Chain, Sources, payout, proof};
use toketoke_chains::scval::{self, FromScVal};
use toketoke_chains::stellar::rpc::Transport;
use toketoke_chains::stellar::{self, Http, Key, Network, Rpc, read::read, rpc, rules, submit};
use tokio::sync::Mutex;

use crate::chain::{
    AccountState, Block, BlockTx, Bridge, Built, Call, ChainError, Chains, Coin, Deposit,
    DepositScript, DepositState, Event, Fate, Member, OrderState, Output, Prepared, Result, Stage,
    Stop, Terms, Tip, Txid, Wallet, Withdrawal,
};
use crate::routes::{Current, Deployment, Route};

mod gateway;
mod thruput;

/// The views of the bridge are simulated calls, so one reading serves every job for a moment.
const CACHE: Duration = Duration::from_secs(10);
/// Headers in one call of the light client, about 3.3 million instructions of 400 each. Halved while it refuses.
const HEADERS_PER_CALL: u32 = 40;
/// Blocks to walk back looking for one both chains know.
const DEEPEST_REORG: u32 = 100;
/// How far back the first reading of events goes, about a day of ledgers.
const FIRST_EVENTS_LEDGERS: u32 = 17_000;
const EVENTS_PER_PAGE: u32 = 100;
/// A payout with its fee child, generously: two inputs with all their signatures.
const PAYOUT_VBYTES: u64 = 1_000;
/// The fee child with one coin.
const CHILD_VBYTES: u64 = 163;
/// The smallest change Bitcoin relays.
const DUST_SATS: u64 = 546;
const SATS_PER_UNIT: i64 = toketoke_chains::bridge::SATS_PER_UNIT;

pub struct Live {
    rpc: Rpc<Http>,
    /// For what the typed client leaves out: the time of a transaction's ledger.
    http: Http,
    listed: Vec<Listed>,
    network: Network,
    bitcoin: Sources,
    hrp: BitcoinNetwork,
    contract: String,
    relayer: Key,
    /// The newest ledger that a transaction of ours is in. What the next one is built on has to include it.
    seen: AtomicU32,
    fee_wallet: SecretKey,
    fee_rate: u64,
    fee_rate_max: u64,
    start: Option<u64>,
    cache: Mutex<Option<(Instant, Bridge, Config)>>,
    sets: gateway::Remembered<Current>,
    ceilings: gateway::Remembered<i128>,
    /// A node indexes one new address at a time and refuses the second one meanwhile.
    indexing: Mutex<()>,
    routes: Vec<Arc<Route>>,
    thruput: Option<thruput::Reached>,
}

/// Secrets are read once and never printed.
pub struct Settings {
    pub rpc_url: String,
    pub passphrase: String,
    /// One or more, with commas between them.
    pub bitcoin_urls: String,
    pub bitcoin_network: String,
    pub bridge: String,
    pub relayer_secret: String,
    pub fee_wallet_secret: String,
    pub fee_rate: u64,
    pub fee_rate_max: u64,
    /// The light client's checkpoint.
    pub start: Option<u64>,
    /// Who the deployment says holds which keys. Believed only where the chains say the same.
    pub members: Vec<Listed>,
    /// The routes that have a server to ask.
    pub routes: Vec<Reached>,
    /// The escrow for Thruput, and a server of that network.
    pub thruput: Option<(crate::thruput::Deployment, String)>,
}

/// A route of the deployment, the server of its network and the secret of our account there.
pub struct Reached {
    deployment: Deployment,
    url: String,
    key: [u8; 32],
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Listed {
    name: String,
    account: String,
    attestation_key: Option<String>,
    bitcoin_key: String,
}

/// What is used of the deployment file.
#[derive(Debug, Default, serde::Deserialize)]
struct DeploymentFile {
    #[serde(default)]
    members: Vec<Listed>,
    bitcoin: Option<BitcoinSide>,
    #[serde(default)]
    routes: Vec<Deployment>,
    thruput: Option<crate::thruput::Deployment>,
}

#[derive(Debug, serde::Deserialize)]
struct BitcoinSide {
    checkpoint: Checkpoint,
}

#[derive(Debug, serde::Deserialize)]
struct Checkpoint {
    height: u64,
}

fn deployment(path: Option<String>) -> anyhow::Result<DeploymentFile> {
    let Some(path) = path else {
        return Ok(DeploymentFile::default());
    };
    let text = std::fs::read_to_string(&path).with_context(|| format!("DEPLOYMENT_FILE {path}"))?;
    serde_json::from_str(&text).with_context(|| format!("DEPLOYMENT_FILE {path}"))
}

/// `ETH_RPC_URL` and `ETH_KEY` and so on. A route without its URL is off.
fn reached(
    routes: Vec<Deployment>,
    get: &impl Fn(&str) -> Option<String>,
) -> anyhow::Result<Vec<Reached>> {
    routes
        .into_iter()
        .filter_map(|deployment| {
            let prefix = deployment.asset.to_uppercase();
            let url = get(&format!("{prefix}_RPC_URL"))?;
            let name = format!("{prefix}_KEY");
            let key = get(&name)
                .and_then(|hex| hex::decode(hex).ok())
                .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                .with_context(|| format!("{name} is not 32 bytes in hex"));
            Some(key.map(|key| Reached {
                deployment,
                url,
                key,
            }))
        })
        .collect()
}

impl Settings {
    pub fn from(get: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let need = |name: &str| get(name).with_context(|| format!("{name} is not set"));
        let file = deployment(get("DEPLOYMENT_FILE"))?;
        Ok(Self {
            rpc_url: get("STELLAR_RPC_URL")
                .unwrap_or_else(|| "https://soroban-testnet.stellar.org".into()),
            passphrase: get("STELLAR_PASSPHRASE")
                .unwrap_or_else(|| "Test SDF Network ; September 2015".into()),
            bitcoin_urls: get("BITCOIN_URL").unwrap_or_else(|| {
                "https://mempool.space/signet/api,https://blockstream.info/signet/api".into()
            }),
            bitcoin_network: get("BITCOIN_NETWORK").unwrap_or_else(|| "signet".into()),
            bridge: need("BRIDGE_CONTRACT")?,
            relayer_secret: need("RELAYER_SECRET")?,
            fee_wallet_secret: need("FEE_WALLET_SECRET")?,
            fee_rate: get("BITCOIN_FEE_RATE")
                .map_or(Ok(2), |v| v.parse())
                .context("BITCOIN_FEE_RATE")?,
            fee_rate_max: get("BITCOIN_FEE_RATE_MAX")
                .map_or(Ok(50), |v| v.parse())
                .context("BITCOIN_FEE_RATE_MAX")?,
            start: file.bitcoin.map(|b| b.checkpoint.height),
            members: file.members,
            routes: reached(file.routes, &get)?,
            // Off without its URL, like a route.
            thruput: file.thruput.zip(get("THRUPUT_RPC_URL")),
        })
    }
}

fn unreachable(e: impl std::fmt::Display) -> ChainError {
    ChainError::Unreachable(e.to_string())
}

fn refused(e: impl std::fmt::Display) -> ChainError {
    ChainError::Refused(e.to_string())
}

fn from_read(e: stellar::read::Error) -> ChainError {
    match e {
        stellar::read::Error::Refused { .. } => refused(e),
        other => unreachable(other),
    }
}

fn from_btc(e: btc::Error) -> ChainError {
    match e {
        btc::Error::Declined { .. } => refused(e),
        btc::Error::Unanswered { .. } => unreachable(e),
    }
}

fn from_submit(e: submit::Error) -> ChainError {
    match e {
        submit::Error::Refused(why) => ChainError::Refused(why),
        other => unreachable(other),
    }
}

fn value<T: FromScVal>(v: &ScVal) -> Result<T> {
    T::from_scval(v).map_err(unreachable)
}

fn entry<T: FromScVal>(v: &ScVal, name: &'static str) -> Result<T> {
    scval::field(v, name).map_err(unreachable)
}

fn txid(t: &Txid) -> BitcoinTxid {
    BitcoinTxid::from_byte_array(*t)
}

fn outpoint_bytes(t: &Txid, vout: u32) -> [u8; 36] {
    let mut o = [0; 36];
    o[..32].copy_from_slice(t);
    o[32..].copy_from_slice(&vout.to_le_bytes());
    o
}

fn satoshis(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

fn contract_id(address: &str) -> Result<[u8; 32]> {
    stellar_strkey::Contract::from_string(address)
        .map(|c| c.0)
        .map_err(refused)
}

impl Live {
    pub fn new(s: Settings) -> anyhow::Result<Self> {
        let hrp = match s.bitcoin_network.as_str() {
            "signet" => BitcoinNetwork::Signet,
            "regtest" => BitcoinNetwork::Regtest,
            other => anyhow::bail!("BITCOIN_NETWORK is signet or regtest, not {other}"),
        };
        let network = Network::new(&s.passphrase);
        let routes = s
            .routes
            .into_iter()
            .map(|r| Route::open(r.deployment, network.0, &r.url, r.key).map(Arc::new))
            .collect::<anyhow::Result<_>>()?;
        let thruput = s.thruput;
        let thruput = thruput.map(|(d, url)| thruput::Reached::new(d, network.0, &url));
        Ok(Self {
            routes,
            thruput: thruput.transpose()?,
            rpc: Rpc::new(Http::new(s.rpc_url.clone())),
            http: Http::new(s.rpc_url),
            listed: s.members,
            network,
            bitcoin: Sources::from_urls(&s.bitcoin_urls).context("BITCOIN_URL names no source")?,
            hrp,
            contract: s.bridge,
            // The values stay out of the messages.
            seen: AtomicU32::new(0),
            relayer: Key::from_secret(&s.relayer_secret)
                .ok()
                .context("RELAYER_SECRET is not a secret seed")?,
            fee_wallet: SecretKey::from_str(&s.fee_wallet_secret)
                .ok()
                .context("FEE_WALLET_SECRET is not 32 bytes in hex")?,
            fee_rate: s.fee_rate,
            fee_rate_max: s.fee_rate_max,
            start: s.start,
            cache: Mutex::new(None),
            sets: gateway::Remembered::default(),
            ceilings: gateway::Remembered::default(),
            indexing: Mutex::new(()),
        })
    }

    fn views(&self) -> bridge::Bridge<'_, Http> {
        bridge::Bridge {
            rpc: &self.rpc,
            contract: &self.contract,
        }
    }

    async fn ask(&self, contract: &str, function: &str, args: Vec<ScVal>) -> Result<ScVal> {
        read(&self.rpc, contract, function, args)
            .await
            .map(|(_, v)| v)
            .map_err(from_read)
    }

    /// The bridge and its neighbours, at most `CACHE` old.
    async fn state(&self) -> Result<(Bridge, Config)> {
        let mut cache = self.cache.lock().await;
        if let Some((at, bridge, config)) = cache.as_ref()
            && at.elapsed() < CACHE
        {
            return Ok((bridge.clone(), config.clone()));
        }
        let (bridge, config) = self.read_state().await?;
        *cache = Some((Instant::now(), bridge.clone(), config.clone()));
        Ok((bridge, config))
    }

    async fn read_state(&self) -> Result<(Bridge, Config)> {
        let views = self.views();
        let ledger = self.rpc.window().await.map_err(unreachable)?.latest;
        let config = views.config().await.map_err(from_read)?;
        // Independent reads go together: one after the other they take longer than a ledger.
        let (raw, version, stops, limits) = tokio::try_join!(
            self.ask(&self.contract, "config", vec![]),
            async { views.version().await.map_err(from_read) },
            async { views.stops().await.map_err(from_read) },
            async { views.limits().await.map_err(from_read) },
        )?;
        let (issuer, rules, light, set, asset) = tokio::try_join!(
            async { views.issuer_state(&config.issuer).await.map_err(from_read) },
            self.ask(&config.issuer, "rules", vec![]),
            async { views.light_tip(&config.spv).await.map_err(from_read) },
            async { views.current_set(&config.registry).await.map_err(from_read) },
            self.ask(&config.token, "name", vec![]),
        )?;
        let vault = views.vault(version).await.map_err(from_read)?;
        let guardians = views
            .guardian_set(&config.registry, set)
            .await
            .map_err(from_read)?;
        let ScVal::Vec(Some(watchers)) = scval::entry(&raw, "watchers").map_err(unreachable)?
        else {
            return Err(unreachable("the watchers are not a list"));
        };
        let watchers = watchers
            .iter()
            .map(value::<String>)
            .collect::<Result<Vec<_>>>()?;
        let (burst, ceiling): (i128, i128) = (entry(&rules, "burst")?, entry(&rules, "ceiling")?);
        let ScVal::String(asset) = asset else {
            return Err(unreachable("the token has no name"));
        };
        let mut vault_addresses = Vec::new();
        for v in 0..=version {
            let script = views.vault(v).await.map_err(from_read)?.script_pubkey;
            vault_addresses.push(self.address_of(&ScriptBuf::from_bytes(script.to_vec()))?);
        }
        // Watchers are the operators and then the co-signers, in the order of their vault keys.
        let keys = |all: &[u8]| all.chunks(33).map(hex::encode).collect::<Vec<_>>();
        let operators = keys(&vault.keys.operators);
        let cosigners = keys(&vault.keys.cosigners);
        if config.relayer != self.relayer.address() {
            tracing::error!(
                ours = %self.relayer.address(),
                on_chain = %config.relayer,
                "we are not the bridge's relayer any more: approvals now wait out its patience"
            );
        }
        let attesting: Vec<String> = guardians.keys.iter().map(hex::encode).collect();
        let members = watchers
            .into_iter()
            .enumerate()
            .map(|(i, account)| {
                // An entry of the deployment counts when the chains hold every key it claims.
                let entry = self.listed.iter().find(|l| {
                    l.account == account
                        && (operators.contains(&l.bitcoin_key)
                            || cosigners.contains(&l.bitcoin_key))
                        && l.attestation_key
                            .as_ref()
                            .is_none_or(|k| attesting.contains(k))
                });
                let vault_key = entry
                    .map(|l| l.bitcoin_key.clone())
                    .or_else(|| operators.iter().chain(&cosigners).nth(i).cloned());
                Member {
                    name: entry.map(|l| l.name.clone()),
                    cosigner: vault_key.as_ref().is_some_and(|k| cosigners.contains(k)),
                    account,
                    vault_key,
                    attestation_key: entry.and_then(|l| l.attestation_key.clone()),
                }
            })
            .collect();
        let sats = |units: i128| {
            u64::try_from(units.max(0) * i128::from(SATS_PER_UNIT)).unwrap_or(u64::MAX)
        };
        let bridge = Bridge {
            ledger: u64::from(ledger.sequence),
            ledger_time: ledger.closed_at,
            bridge_contract: self.contract.clone(),
            bitcoin_client_contract: config.spv.clone(),
            guardian_registry_contract: config.registry.clone(),
            issuer_contract: config.issuer.clone(),
            token_contract: config.token.clone(),
            token_asset: asset.0.to_utf8_string_lossy(),
            guardian_set: set,
            vault_version: version,
            guardian_threshold: guardians.threshold,
            members,
            credits_stop: stops.credits.then_some(Stop {
                by: None,
                since: None,
                until: None,
            }),
            payouts_stop: (stops.payouts_until > ledger.closed_at).then_some(Stop {
                by: None,
                since: None,
                until: Some(stops.payouts_until),
            }),
            issue_available_sats: satoshis(limits.credit),
            issue_total_remaining_sats: sats(ceiling - issuer.issued),
            payout_available_sats: satoshis(limits.payout),
            minimum_sats: satoshis(config.min_amount),
            smallest_coin_sats: satoshis(config.min_coin),
            maximum_deposit_sats: sats(burst),
            maximum_payout_sats: satoshis(config.window_sats),
            large_payout_sats: satoshis(config.large_sats),
            large_payout_wait_seconds: config.large_delay,
            fee_floor_sats: satoshis(config.fee_min * SATS_PER_UNIT),
            fee_basis_points: u32::try_from(config.fee_ppm / 100).map_err(unreachable)?,
            confirmations: config.final_confirmations,
            refund_blocks: config.refund_after,
            issued_sats: sats(issuer.issued),
            vault_addresses,
            light_height: u64::from(light.height),
        };
        Ok((bridge, config))
    }

    async fn stop_event(&self, name: &str, e: &rpc::Event, tx: [u8; 32]) -> Result<Option<Event>> {
        let ledger = e.ledger;
        let deposits = name.starts_with("credits_");
        Ok(Some(match name {
            "credits_stopped" | "payouts_stopped" => Event::Stopped {
                deposits,
                by: entry(&e.value, "by")?,
                until: if deposits {
                    None
                } else {
                    Some(entry(&e.value, "until")?)
                },
                ledger,
                at: self.stellar_time(&tx).await?,
                tx,
            },
            "credits_resumed" | "payouts_resumed" => Event::Resumed {
                deposits,
                ledger,
                tx,
            },
            _ => return Ok(None),
        }))
    }

    fn address_of(&self, script: &ScriptBuf) -> Result<String> {
        Address::from_script(script, self.hrp)
            .map(|a| a.to_string())
            .map_err(refused)
    }

    fn address(&self, text: &str) -> Result<Address> {
        Address::from_str(text)
            .map_err(refused)?
            .require_network(self.hrp)
            .map_err(refused)
    }

    async fn history_of(&self, script: &ScriptBuf) -> Result<Vec<btc::Received>> {
        let _one = self.indexing.lock().await;
        self.bitcoin.history(script).await.map_err(from_btc)
    }

    async fn history(&self, address: &str) -> Result<Vec<btc::Received>> {
        self.history_of(&self.address(address)?.script_pubkey())
            .await
    }

    fn terms(&self, t: &Terms) -> Result<bridge::Terms> {
        Ok(bridge::Terms {
            version: t.version,
            to: t.to.clone(),
            salt: t.salt,
            refund: <[u8; 20]>::try_from(t.refund.as_slice()).map_err(refused)?,
        })
    }

    async fn raw_tx(&self, id: &Txid) -> Result<Transaction> {
        let raw = self.bitcoin.raw_tx(&txid(id)).await.map_err(from_btc)?;
        proof::parse_tx(&raw.ok_or_else(|| refused("Bitcoin does not know the transaction"))?)
            .map_err(from_btc)
    }

    async fn inclusion(&self, id: &Txid) -> Result<ScVal> {
        let found = proof::inclusion(&self.bitcoin, &txid(id))
            .await
            .map_err(from_btc)?;
        found
            .ok_or_else(|| refused("not in a block"))?
            .to_scval()
            .map_err(unreachable)
    }

    /// The message of a deposit, as the registry hashes it.
    async fn attestation_digest(&self, d: &Deposit, set: u32, expiry: u64) -> Result<[u8; 32]> {
        let (_, config) = self.state().await?;
        let script = self
            .views()
            .deposit_address(&self.terms(&d.terms)?)
            .await
            .map_err(from_read)?
            .1;
        let mut amount = [0; 32];
        amount[24..].copy_from_slice(&d.sats.to_be_bytes());
        let recipient = scval::parse_address(&d.terms.to)
            .map_err(refused)?
            .to_xdr(Limits::none())
            .map_err(refused)?;
        Ok(attest::Transfer {
            action: attest::Action::Mint,
            source: attest::SourceEvent {
                network: config.bitcoin_network,
                emitter: Sha256::digest(script).into(),
                id: d.txid,
                index: d.vout,
            },
            destination_network: self.network.0,
            destination_contract: contract_id(&config.registry)?,
            asset: attest::asset_id(config.bitcoin_network, &[]),
            amount,
            recipient,
            guardian_set: set,
            expiry,
        }
        .digest())
    }

    async fn order(&self, id: &Txid) -> Result<bridge::Order> {
        self.views()
            .order(id)
            .await
            .map_err(from_read)?
            .ok_or_else(|| refused("no such order"))
    }

    /// The vault's witness script of one version of its keys.
    async fn vault_script(&self, version: u32) -> Result<ScriptBuf> {
        let (_, config) = self.state().await?;
        let keys = self.views().vault(version).await.map_err(from_read)?.keys;
        let locks = Locks {
            operators: Group {
                need: keys.quorum,
                keys: &keys.operators,
            },
            cosigners: Group {
                need: keys.cosign,
                keys: &keys.cosigners,
            },
        };
        let recovery = Group {
            need: keys.recover,
            keys: &keys.recovery,
        };
        let built = script::vault_script(&locks, &recovery, config.recover_after);
        Ok(ScriptBuf::from_bytes(built.as_slice().to_vec()))
    }

    /// The unsigned transaction of an order and what each input spends.
    async fn spends(&self, id: &Txid) -> Result<(Transaction, Vec<payout::Spend>)> {
        let tx = proof::parse_tx(&self.order(id).await?.raw).map_err(from_btc)?;
        let mut spends = Vec::new();
        for input in &tx.input {
            let prev = input.previous_output.txid.to_byte_array();
            let vout = input.previous_output.vout;
            let coin = self
                .views()
                .coin(&outpoint_bytes(&prev, vout))
                .await
                .map_err(from_read)?;
            let coin = coin.ok_or_else(|| refused("an input is not a coin of the bridge"))?;
            let witness_script = if coin.deposit {
                let terms = self
                    .views()
                    .terms(&outpoint_bytes(&prev, vout))
                    .await
                    .map_err(from_read)?;
                let terms =
                    terms.ok_or_else(|| refused("the bridge has no terms for a deposit coin"))?;
                let built = self
                    .views()
                    .deposit_address(&terms)
                    .await
                    .map_err(from_read)?;
                ScriptBuf::from_bytes(built.0)
            } else {
                self.vault_script(coin.version).await?
            };
            spends.push(payout::Spend {
                witness_script,
                sats: satoshis(coin.sats),
            });
        }
        Ok((tx, spends))
    }

    async fn free(&self, t: &Txid, vout: u32) -> Result<Option<(u64, [u8; 36])>> {
        let point = outpoint_bytes(t, vout);
        let coin = self.views().coin(&point).await.map_err(from_read)?;
        Ok(coin
            .filter(|c| c.state == CoinState::Free)
            .map(|c| (satoshis(c.sats), point)))
    }

    /// Coins for payouts of `pays` satoshis, from `candidates` in their order, and one more while the change is too
    /// small to exist.
    async fn select(&self, pays: u64, minimum_change: u64, candidates: &[Coin]) -> Result<Vec<u8>> {
        let mut chosen = Vec::new();
        let mut total = 0;
        for coin in candidates {
            let Some((sats, point)) = self.free(&coin.txid, coin.vout).await? else {
                continue;
            };
            chosen.push(point);
            total += sats;
            if total >= pays && (total == pays || total - pays >= minimum_change) {
                // The bridge wants them in ascending order.
                chosen.sort_unstable();
                return Ok(chosen.concat());
            }
        }
        Err(refused("the vault has no coins that cover this payout yet"))
    }

    /// The next contract call for `call`, or None when there is nothing to do.
    async fn build(&self, call: &Call) -> Result<Option<(String, &'static str, Vec<ScVal>)>> {
        if let Call::RouteCredit { .. } = call {
            return self.route_credit(call).await;
        }
        if let Call::Release { .. } = call {
            return self.release(call).await;
        }
        let (bridge, config) = self.state().await?;
        let own = self.contract.clone();
        Ok(Some(match call {
            Call::Headers => return self.headers(&config).await,
            Call::Credit {
                deposit,
                guardian_set,
                expiry,
                signatures,
            } => {
                let set = self
                    .views()
                    .guardian_set(&config.registry, *guardian_set)
                    .await
                    .map_err(from_read)?;
                let indexed = signatures
                    .iter()
                    .map(|(key, signature)| {
                        let index = set.keys.iter().position(|k| k.as_slice() == key);
                        let index = index.and_then(|i| u32::try_from(i).ok());
                        let signature =
                            <[u8; 64]>::try_from(signature.as_slice()).map_err(refused)?;
                        Ok((
                            index.ok_or_else(|| refused("not a key of the set"))?,
                            signature,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let raw = proof::stripped(&self.raw_tx(&deposit.txid).await?);
                (
                    own,
                    "credit",
                    vec![
                        self.terms(&deposit.terms)?
                            .to_scval()
                            .map_err(unreachable)?,
                        scval::bytes(&raw).map_err(unreachable)?,
                        ScVal::U32(deposit.vout),
                        self.inclusion(&deposit.txid).await?,
                        bridge::attestation(*guardian_set, *expiry, &indexed)
                            .map_err(unreachable)?,
                    ],
                )
            }
            Call::Approve { withdrawals, coins } => {
                let mut ids = withdrawals.clone();
                ids.sort_unstable();
                let mut pays = 0;
                for id in &ids {
                    let w = self.views().withdrawal(id).await.map_err(from_read)?;
                    let w = w.filter(|w| {
                        w.stage == ContractStage::Requested || w.stage == ContractStage::Unpaid
                    });
                    let Some(w) = w else { return Ok(None) };
                    pays += satoshis(w.sats);
                }
                let inputs = self.select(pays, satoshis(config.min_coin), coins).await?;
                (
                    own,
                    "approve",
                    vec![
                        scval::address(&self.relayer.address()).map_err(unreachable)?,
                        scval::bytes(&inputs).map_err(unreachable)?,
                        scval::bytes(&ids.concat()).map_err(unreachable)?,
                    ],
                )
            }
            Call::Settle { order } => {
                if self.order(order).await?.status != Status::Open {
                    return Ok(None);
                }
                (
                    own,
                    "settle",
                    vec![
                        scval::bytes(order).map_err(unreachable)?,
                        self.inclusion(order).await?,
                    ],
                )
            }
            Call::RouteCredit { .. } | Call::Release { .. } => return Ok(None),
            Call::Relocate { deposits } => {
                let mut points = Vec::new();
                let mut total = 0;
                for d in deposits {
                    if let Some((sats, point)) = self.free(&d.txid, d.vout).await? {
                        points.push(point);
                        total += sats;
                    }
                }
                if points.is_empty() || total < bridge.minimum_sats {
                    return Ok(None);
                }
                points.sort_unstable();
                (
                    own,
                    "relocate",
                    vec![
                        scval::bytes(&points.concat()).map_err(unreachable)?,
                        ScVal::U32(1),
                    ],
                )
            }
        }))
    }

    async fn headers(&self, config: &Config) -> Result<Option<(String, &'static str, Vec<ScVal>)>> {
        let light = self
            .views()
            .light_tip(&config.spv)
            .await
            .map_err(from_read)?;
        let tip = self.bitcoin.tip().await.map_err(from_btc)?;
        let mut parent = light.height.min(tip.height);
        // Walk back past a reorganisation to the last block both know.
        loop {
            let ours = self
                .bitcoin
                .block_hash(parent)
                .await
                .map_err(from_btc)?
                .to_byte_array();
            let theirs = self
                .ask(&config.spv, "hash_at", vec![ScVal::U32(parent)])
                .await?;
            if value::<Option<[u8; 32]>>(&theirs)? == Some(ours) {
                break;
            }
            parent = parent
                .checked_sub(1)
                .filter(|p| light.height.saturating_sub(*p) <= DEEPEST_REORG)
                .ok_or_else(|| refused("no recent block in common with the light client"))?;
        }
        if parent >= tip.height {
            return Ok(None);
        }
        let params = self.ask(&config.spv, "params", vec![]).await?;
        let challenge: Vec<u8> = entry(&params, "challenge")?;
        let challenge = (!challenge.is_empty()).then_some(challenge.as_slice());
        let mut count = HEADERS_PER_CALL;
        loop {
            let started = std::time::Instant::now();
            let batch = self.fetch(parent, count, challenge).await?;
            let fetched_ms = started.elapsed().as_millis();
            let headers = batch.headers.len() / 80;
            tracing::debug!(headers, fetched_ms, "read headers");
            let signatures = batch
                .signatures
                .iter()
                .map(proof::BlockSig::to_scval)
                .collect::<scval::Result<Vec<_>>>();
            let args = vec![
                ScVal::U32(batch.parent),
                scval::bytes(&batch.headers).map_err(unreachable)?,
                scval::vec(signatures.map_err(unreachable)?).map_err(unreachable)?,
            ];
            // Simulated here, so that a call too large for a ledger is made smaller.
            let fits = read(&self.rpc, &config.spv, "submit", args.clone()).await;
            if count == 1 || !matches!(fits, Err(stellar::read::Error::Refused { .. })) {
                return Ok(Some((config.spv.clone(), "submit", args)));
            }
            count /= 2;
        }
    }

    /// Reading the blocks is what takes the time, so they are read in four parts at once.
    async fn fetch(
        &self,
        parent: u32,
        count: u32,
        challenge: Option<&[u8]>,
    ) -> Result<proof::HeaderBatch> {
        let part = |n: u32| {
            let size = count.div_ceil(4);
            let from = count.min(n * size);
            proof::headers(
                &self.bitcoin,
                parent + from,
                size.min(count - from),
                challenge,
            )
        };
        let (mut all, b, c, d) =
            tokio::try_join!(part(0), part(1), part(2), part(3)).map_err(from_btc)?;
        for next in [b, c, d] {
            all.headers.extend(next.headers);
            all.signatures.extend(next.signatures);
        }
        Ok(all)
    }

    async fn holder_of(&self, address: &str, asset: &str) -> Result<AccountState> {
        // A contract holds its balance in the token contract and needs no trustline.
        if address.starts_with('C') {
            return Ok(AccountState {
                exists: true,
                trusts_token: true,
            });
        }
        let account_id = Key::account_from(address).map_err(refused)?;
        let asset = trustline(asset).ok_or_else(|| refused("unreadable asset"))?;
        let exists = self
            .entry_exists(LedgerKey::Account(LedgerKeyAccount {
                account_id: account_id.clone(),
            }))
            .await?;
        let trusts_token = self
            .entry_exists(LedgerKey::Trustline(LedgerKeyTrustLine {
                account_id,
                asset,
            }))
            .await?;
        Ok(AccountState {
            exists,
            trusts_token,
        })
    }

    /// Where reading events starts when there is no cursor.
    async fn first_events_ledger(&self) -> Result<u32> {
        let window = self.rpc.window().await.map_err(unreachable)?;
        Ok(window
            .latest
            .sequence
            .saturating_sub(FIRST_EVENTS_LEDGERS)
            .max(window.oldest.sequence + 10))
    }

    async fn entry_exists(&self, key: LedgerKey) -> Result<bool> {
        let (_, found) = self.rpc.entries(&[key], 0).await.map_err(unreachable)?;
        Ok(found.into_iter().next().flatten().is_some())
    }
}

fn header_time(header: &[u8; 80]) -> u64 {
    u64::from(u32::from_le_bytes([
        header[68], header[69], header[70], header[71],
    ]))
}

fn trustline(asset: &str) -> Option<TrustLineAsset> {
    let (code, issuer) = asset.split_once(':')?;
    let issuer: AccountId = Key::account_from(issuer).ok()?;
    let mut bytes = [0; 12];
    bytes
        .get_mut(..code.len())?
        .copy_from_slice(code.as_bytes());
    Some(if code.len() <= 4 {
        let [a, b, c, d, ..] = bytes;
        TrustLineAsset::CreditAlphanum4(AlphaNum4 {
            asset_code: AssetCode4([a, b, c, d]),
            issuer,
        })
    } else {
        TrustLineAsset::CreditAlphanum12(AlphaNum12 {
            asset_code: AssetCode12(bytes),
            issuer,
        })
    })
}

impl Live {
    /// Keeps the ledger of a transaction that is in one.
    fn judged(&self, fate: &submit::Fate) -> Fate {
        let (fate, ledger) = match *fate {
            submit::Fate::Applied { ledger, .. } => (Fate::Applied, ledger),
            submit::Fate::Failed { ledger } => (Fate::Failed, ledger),
            submit::Fate::Dead => return Fate::Dead,
            submit::Fate::Open => return Fate::Open,
        };
        self.seen.fetch_max(ledger, Ordering::Relaxed);
        fate
    }
}

#[async_trait]
impl Chains for Live {
    async fn bridge(&self) -> Result<Bridge> {
        Ok(self.state().await?.0)
    }

    async fn bitcoin_tip(&self) -> Result<Tip> {
        let tip = self.bitcoin.tip().await.map_err(from_btc)?;
        let header = self.bitcoin.header(&tip.hash).await.map_err(from_btc)?;
        Ok(Tip {
            height: u64::from(tip.height),
            time: header_time(&header),
        })
    }

    async fn deposit_script(
        &self,
        to: &str,
        salt: u32,
        refund_address: &str,
    ) -> Result<DepositScript> {
        let script = self.address(refund_address)?.script_pubkey();
        if !script.is_p2wpkh() {
            return Err(refused(
                "The refund address is not an ordinary address of a single key.",
            ));
        }
        let refund = <[u8; 20]>::try_from(&script.as_bytes()[2..]).map_err(refused)?;
        let version = self.state().await?.0.vault_version;
        let terms = bridge::Terms {
            version,
            to: to.into(),
            salt,
            refund,
        };
        let (witness_script, spk) = self
            .views()
            .deposit_address(&terms)
            .await
            .map_err(from_read)?;
        Ok(DepositScript {
            address: self.address_of(&ScriptBuf::from_bytes(spk.to_vec()))?,
            version,
            refund: refund.to_vec(),
            witness_script,
            script_pubkey: spk.to_vec(),
        })
    }

    fn output_script(&self, address: &str) -> Option<Vec<u8>> {
        let script = self.address(address).ok()?.script_pubkey();
        (script.len() <= 34).then(|| script.into_bytes())
    }

    fn valid_stellar_address(&self, address: &str) -> bool {
        scval::parse_address(address).is_ok()
    }

    fn withdrawal_id(&self, owner: &str, salt: &[u8; 32]) -> Result<[u8; 32]> {
        let owner = scval::address(owner)
            .map_err(refused)?
            .to_xdr(Limits::none())
            .map_err(refused)?;
        Ok(Sha256::new()
            .chain_update(owner)
            .chain_update(salt)
            .finalize()
            .into())
    }

    fn request_arguments(
        &self,
        owner: &str,
        salt: &[u8; 32],
        units: i128,
        script: &[u8],
    ) -> Result<Vec<(String, String)>> {
        let arguments = [
            ("owner", scval::address(owner).map_err(refused)?),
            ("salt", scval::bytes(salt).map_err(refused)?),
            ("units", ScVal::I64(i64::try_from(units).map_err(refused)?)),
            ("script", scval::bytes(script).map_err(refused)?),
        ];
        arguments
            .into_iter()
            .map(|(name, v)| {
                Ok((
                    name.into(),
                    v.to_xdr_base64(Limits::none()).map_err(refused)?,
                ))
            })
            .collect()
    }

    async fn is_coinbase(&self, id: &Txid) -> Result<bool> {
        let raw = self.bitcoin.raw_tx(&txid(id)).await.map_err(from_btc)?;
        let raw = raw.ok_or_else(|| unreachable("Bitcoin no longer has the transaction"))?;
        let tx: Transaction = bitcoin::consensus::deserialize(&raw).map_err(unreachable)?;
        Ok(tx.is_coinbase())
    }

    async fn outputs(&self, address: &str) -> Result<Vec<Output>> {
        Ok(self
            .history(address)
            .await?
            .into_iter()
            .filter(|r| !r.spent)
            .map(|r| Output {
                txid: r.outpoint.txid.to_byte_array(),
                vout: r.outpoint.vout,
                sats: r.sats,
                height: r.height.map(u64::from),
            })
            .collect())
    }

    fn scan_start(&self) -> Option<u64> {
        self.start
    }

    async fn block_hash(&self, height: u64) -> Result<Option<[u8; 32]>> {
        let tip = self.bitcoin.tip().await.map_err(from_btc)?;
        let height = u32::try_from(height).map_err(refused)?;
        if height > tip.height {
            return Ok(None);
        }
        let hash = self.bitcoin.block_hash(height).await.map_err(from_btc)?;
        Ok(Some(hash.to_byte_array()))
    }

    async fn block(&self, height: u64) -> Result<Option<Block>> {
        let Some(hash) = self.block_hash(height).await? else {
            return Ok(None);
        };
        let raw = self
            .bitcoin
            .raw_block(&BlockHash::from_byte_array(hash))
            .await
            .map_err(from_btc)?;
        let block: bitcoin::Block = bitcoin::consensus::deserialize(&raw).map_err(unreachable)?;
        let txs = block
            .txdata
            .iter()
            .map(|t| BlockTx {
                txid: t.compute_txid().to_byte_array(),
                spends: t
                    .input
                    .iter()
                    .map(|i| {
                        (
                            i.previous_output.txid.to_byte_array(),
                            i.previous_output.vout,
                        )
                    })
                    .collect(),
                outputs: t
                    .output
                    .iter()
                    .map(|o| (o.script_pubkey.to_bytes(), o.value.to_sat()))
                    .collect(),
            })
            .collect();
        Ok(Some(Block {
            hash,
            prev: block.header.prev_blockhash.to_byte_array(),
            txs,
        }))
    }

    async fn bitcoin_confirmations(&self, id: &Txid) -> Result<Option<u64>> {
        let Some(height) = self.bitcoin.tx_height(&txid(id)).await.map_err(from_btc)? else {
            return Ok(None);
        };
        let tip = self.bitcoin.tip().await.map_err(from_btc)?.height;
        Ok(Some(u64::from(btc::confirmations(tip, height))))
    }

    async fn stellar_transaction(&self, hash: &[u8; 32]) -> Result<Option<bool>> {
        Ok(
            match self.rpc.transaction(hash).await.map_err(unreachable)?.found {
                rules::Found::Applied { .. } => Some(true),
                rules::Found::Failed { .. } => Some(false),
                rules::Found::NotFound => None,
            },
        )
    }

    async fn account(&self, address: &str) -> Result<AccountState> {
        let asset = self.state().await?.0.token_asset;
        self.holder_of(address, &asset).await
    }

    async fn deposit_state(&self, id: &Txid, vout: u32) -> Result<DepositState> {
        let point = outpoint_bytes(id, vout);
        // A refused deposit has a payout record under the hash of its outpoint.
        let refund: [u8; 32] = Sha256::digest(point).into();
        Ok(
            if self
                .views()
                .withdrawal(&refund)
                .await
                .map_err(from_read)?
                .is_some()
            {
                DepositState::Refused
            } else if self
                .views()
                .coin(&point)
                .await
                .map_err(from_read)?
                .is_some()
            {
                DepositState::Credited
            } else {
                DepositState::Open
            },
        )
    }

    async fn withdrawal(&self, id: &[u8; 32]) -> Result<Option<Withdrawal>> {
        let Some(w) = self.views().withdrawal(id).await.map_err(from_read)? else {
            return Ok(None);
        };
        Ok(Some(Withdrawal {
            sats: satoshis(w.sats),
            fee_sats: satoshis(w.fee * SATS_PER_UNIT),
            recipient: self.address_of(&ScriptBuf::from_bytes(w.script))?,
            stage: match w.stage {
                // A payout that was lost is owed again and can be approved again.
                ContractStage::Requested | ContractStage::Unpaid => Stage::Requested,
                ContractStage::Cancelled => Stage::Cancelled,
                ContractStage::Approved | ContractStage::Paid => Stage::Approved,
            },
            order: w.order,
            requested_at: w.at,
            owner: w.owner,
        }))
    }

    async fn order_state(&self, id: &Txid) -> Result<Option<OrderState>> {
        Ok(self
            .views()
            .order(id)
            .await
            .map_err(from_read)?
            .map(|o| match o.status {
                Status::Open => OrderState::Open,
                Status::Done => OrderState::Done,
                Status::Lost => OrderState::Lost,
            }))
    }

    async fn events(&self, cursor: Option<&str>) -> Result<(Vec<Event>, String)> {
        let since = match cursor {
            Some(c) => rpc::Since::Cursor(c),
            None => rpc::Since::Ledger(self.first_events_ledger().await?),
        };
        let contracts = [self.contract.clone()];
        let page = self
            .rpc
            .events(&contracts, since, EVENTS_PER_PAGE)
            .await
            .map_err(unreachable)?;
        let mut found = Vec::new();
        for e in &page.events {
            let tx: [u8; 32] = hex::decode(&e.tx_hash)
                .ok()
                .and_then(|b| b.try_into().ok())
                .unwrap_or_default();
            let split = |o: [u8; 36]| {
                let (t, v) = o.split_at(32);
                (
                    <Txid>::try_from(t).unwrap_or_default(),
                    u32::from_le_bytes(v.try_into().unwrap_or_default()),
                )
            };
            found.push(match bridge::event(e).map_err(unreachable)? {
                BridgeEvent::Credited { outpoint, .. } => {
                    let (t, vout) = split(outpoint);
                    Event::Credited { txid: t, vout, tx }
                }
                BridgeEvent::Requested { id, .. } => Event::Requested { id, tx },
                BridgeEvent::Cancelled { id } => Event::Cancelled { id, tx },
                BridgeEvent::Recorded { txid, withdrawals } => Event::Approved {
                    ids: withdrawals,
                    order: txid,
                    tx,
                },
                BridgeEvent::Settled { txid } => Event::Settled { order: txid, tx },
                BridgeEvent::Other(name) => match self.stop_event(&name, e, tx).await? {
                    Some(event) => event,
                    None => continue,
                },
                BridgeEvent::Taken { .. } => continue,
            });
        }
        let next = page.cursor.or_else(|| cursor.map(str::to_owned));
        Ok((
            found,
            next.ok_or_else(|| unreachable("the RPC gave no cursor"))?,
        ))
    }

    async fn check_attestation(
        &self,
        deposit: &Deposit,
        guardian_set: u32,
        expiry: u64,
        key: &[u8],
        signature: &[u8],
    ) -> Result<bool> {
        let (bridge, config) = self.state().await?;
        if guardian_set != bridge.guardian_set {
            return Ok(false);
        }
        let set = self
            .views()
            .guardian_set(&config.registry, guardian_set)
            .await
            .map_err(from_read)?;
        let Ok(key) = <[u8; 32]>::try_from(key) else {
            return Ok(false);
        };
        let Some(index) = set.keys.iter().position(|k| *k == key) else {
            return Ok(false);
        };
        if index < 32 && set.revoked & (1 << index) != 0 {
            return Ok(false);
        }
        let (Ok(key), Ok(signature)) = (
            VerifyingKey::from_bytes(&key),
            Signature::from_slice(signature),
        ) else {
            return Ok(false);
        };
        let digest = self
            .attestation_digest(deposit, guardian_set, expiry)
            .await?;
        Ok(key
            .verify_strict(&attest::ed25519_message(&digest), &signature)
            .is_ok())
    }

    async fn order_inputs(&self, id: &Txid) -> Result<Vec<(Txid, u32)>> {
        let tx = proof::parse_tx(&self.order(id).await?.raw).map_err(from_btc)?;
        let point = |o: OutPoint| (o.txid.to_byte_array(), o.vout);
        Ok(tx.input.iter().map(|i| point(i.previous_output)).collect())
    }

    async fn check_payout_signatures(
        &self,
        order: &Txid,
        key: &[u8],
        signatures: &[Vec<u8>],
    ) -> Result<bool> {
        let Ok(key) = payout::Key::try_from(key) else {
            return Ok(false);
        };
        let (tx, spends) = self.spends(order).await?;
        let listed = spends.iter().all(|s| {
            payout::locks(&s.witness_script)
                .is_ok_and(|l| l.operators.keys.contains(&key) || l.cosigners.keys.contains(&key))
        });
        Ok(listed && payout::verify(&tx, &spends, &key, signatures))
    }

    async fn build_payout(
        &self,
        order: &Txid,
        signatures: &[(Vec<u8>, Vec<Vec<u8>>)],
        fees: &[Coin],
        rate: u64,
    ) -> Result<Built> {
        let (tx, spends) = self.spends(order).await?;
        let signatures: BTreeMap<payout::Key, Vec<Vec<u8>>> = signatures
            .iter()
            .filter_map(|(k, s)| Some((payout::Key::try_from(k.as_slice()).ok()?, s.clone())))
            .collect();
        let parent = match payout::finish(&tx, &spends, &signatures) {
            Ok(parent) => parent,
            Err(payout::Error::Missing { .. }) => return Ok(Built::Unsigned),
            Err(e) => return Err(refused(e)),
        };
        let coins: Vec<payout::FeeCoin> = fees
            .iter()
            .map(|c| payout::FeeCoin {
                outpoint: OutPoint::new(txid(&c.txid), c.vout),
                sats: c.sats,
            })
            .collect();
        let child = match payout::pay_for_parent(&parent, &coins, &self.fee_wallet, rate) {
            Ok(child) => child,
            Err(payout::Error::FeeWallet(fee)) => {
                let held: u64 = coins.iter().map(|c| c.sats).sum();
                // Without a coin no fee is worked out, so the size of the payout gives it.
                let size = u64::try_from(parent.vsize()).unwrap_or(u64::MAX);
                let fee = fee.max(rate.saturating_mul(size.saturating_add(CHILD_VBYTES)));
                return Ok(Built::Unfunded {
                    missing_sats: fee.saturating_add(DUST_SATS).saturating_sub(held),
                });
            }
            Err(e) => return Err(refused(e)),
        };
        // The first input is the payout's anchor.
        let spends = child
            .input
            .iter()
            .skip(1)
            .map(|i| {
                (
                    i.previous_output.txid.to_byte_array(),
                    i.previous_output.vout,
                )
            })
            .collect();
        Ok(Built::Package {
            parent: bitcoin::consensus::serialize(&parent),
            child: bitcoin::consensus::serialize(&child),
            spends,
        })
    }

    async fn send_package(&self, parent: &[u8], child: &[u8]) -> Result<()> {
        self.bitcoin
            .broadcast_package(parent, child)
            .await
            .map_err(from_btc)
    }

    async fn stellar_time(&self, hash: &[u8; 32]) -> Result<Option<u64>> {
        let params = serde_json::json!({ "hash": hex::encode(hash) });
        let reply = self
            .http
            .call("getTransaction", params)
            .await
            .map_err(unreachable)?;
        // A string of seconds. Absent once the RPC has forgotten the transaction.
        Ok(reply["createdAt"].as_str().and_then(|t| t.parse().ok()))
    }

    async fn payout_signers(
        &self,
        order: &Txid,
        signatures: &[(Vec<u8>, Vec<Vec<u8>>)],
    ) -> Result<Option<(Vec<Vec<u8>>, u64)>> {
        let Some(Some(height)) = self
            .bitcoin
            .tx_height(&txid(order))
            .await
            .map_err(from_btc)?
        else {
            return Ok(None);
        };
        let block = self.bitcoin.block_hash(height).await.map_err(from_btc)?;
        let header = self.bitcoin.header(&block).await.map_err(from_btc)?;
        let mined = self.raw_tx(order).await?;
        let carried = |signature: &Vec<u8>| {
            mined
                .input
                .iter()
                .flat_map(|i| i.witness.iter())
                .any(|item| {
                    // With or without the byte that names what was signed.
                    item == signature.as_slice()
                        || item
                            .split_last()
                            .is_some_and(|(_, rest)| rest == signature.as_slice())
                })
        };
        let keys = signatures
            .iter()
            .filter(|(_, s)| s.iter().any(carried))
            .map(|(k, _)| k.clone())
            .collect();
        Ok(Some((keys, header_time(&header))))
    }

    fn wallet(&self) -> Wallet {
        let script = payout::fee_wallet_script(&self.fee_wallet);
        Wallet {
            // A script of a key hash always has an address.
            address: self.address_of(&script).unwrap_or_default(),
            needed_sats: self
                .fee_rate
                .saturating_mul(PAYOUT_VBYTES)
                .saturating_add(DUST_SATS),
            rate: self.fee_rate,
            rate_max: self.fee_rate_max.max(self.fee_rate),
        }
    }

    async fn worth_paying(&self, id: &Txid) -> Result<bool> {
        let minimum = self.state().await?.1.min_amount;
        let order = self.order(id).await?;
        Ok(!(order.refund && order.pays < minimum))
    }

    fn relayer(&self) -> String {
        self.relayer.address()
    }

    async fn prepare(&self, call: &Call) -> Result<Option<Prepared>> {
        let Some((contract, function, args)) = self.build(call).await? else {
            return Ok(None);
        };
        let call = stellar::call_of(&contract, function, args).map_err(refused)?;
        let attempt = submit::prepare(
            &self.rpc,
            self.network,
            &self.relayer,
            &[],
            &call,
            self.seen.load(Ordering::Relaxed),
        )
        .await
        .map_err(from_submit)?;
        Ok(Some(Prepared {
            hash: attempt.hash,
            envelope: attempt.xdr,
            built_at: attempt.built_at,
            valid_until: attempt.valid_until,
        }))
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        let attempt = submit::resume(&tx.envelope, self.network, tx.built_at, tx.valid_until)
            .map_err(from_submit)?;
        let fate = submit::follow(&self.rpc, self.network, &self.relayer, &attempt)
            .await
            .map_err(from_submit)?;
        Ok(self.judged(&fate))
    }

    async fn look(&self, tx: &Prepared) -> Result<Fate> {
        let attempt = submit::resume(&tx.envelope, self.network, tx.built_at, tx.valid_until)
            .map_err(from_submit)?;
        let fate = submit::look(&self.rpc, &attempt)
            .await
            .map_err(from_submit)?;
        Ok(self.judged(&fate))
    }
}

#[cfg(test)]
mod tests {
    use super::deployment;

    #[test]
    fn a_deployment_file_names_its_members() {
        let path = std::env::temp_dir().join(format!("deployment-{}.json", std::process::id()));
        let text = r#"{ "environment": "x", "members": [
            { "name": "operator-1", "role": "operator", "account": "GA", "attestation_key": "aa", "bitcoin_key": "02" },
            { "name": "cosigner-1", "role": "cosigner", "account": "GB", "attestation_key": null, "bitcoin_key": "03" }
        ] }"#;
        std::fs::write(&path, text).ok();
        let read = deployment(path.to_str().map(str::to_owned));
        std::fs::remove_file(&path).ok();
        assert_eq!(read.map(|f| f.members.len()).ok(), Some(2));
        assert_eq!(deployment(None).map(|f| f.members.len()).ok(), Some(0));
    }
}
