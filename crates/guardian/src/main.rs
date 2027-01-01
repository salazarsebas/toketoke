//! `toketoke-guardian --config guardian.json --identity operator-1.json [--identity ...]`
//!
//! `toketoke-guardian keys propose|accept|recover ...` changes the keys of a vault by hand, see [`hand`].

mod hand;

use std::{
    collections::BTreeSet,
    fmt::Display,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use toketoke_chains::{
    btc::{
        Chain, Source,
        bitcoin::{BlockHash, hashes::Hash},
    },
    scval,
    stellar::{Network, xdr::ScAddress},
    thruput::Bridge,
    vault::{self, Courier, Kind, Route},
};
use toketoke_guardian::{
    Identity, Item, Journal, Live, LiveGate, LiveHold, Outcome, Pace, Policy, Refusal, Role,
    deposit::{self, Home},
    keys, payout,
    relay::{
        self, Attestation, BurnAttestation, LifeSignature, RouteAttestation, RouteSignature,
        RouteTerms, Server, Signatures, SweepSignature, Work,
    },
    route::{self, Limits, Overrides, Served, Terms, Wanted},
    thruput, turns,
};
use tokio::{
    sync::{Mutex, watch},
    task::JoinSet,
};

/// Pause before a server that did not answer at the start is asked again.
const AGAIN: Duration = Duration::from_secs(2);
/// The longest pause before the keys of a vault are looked at again.
const WATCH: Duration = Duration::from_secs(600);
/// What the operator has to know about them is said again after this time.
const REMIND: Duration = Duration::from_secs(3_600);
const OTHER_FORM: &str = "refused: the server wrote it in another form";
const TESTNET: &str = "Test SDF Network ; September 2015";
const SIGNET_GENESIS: &str = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    server: String,
    /// The bridge contract, `C...`.
    bridge: String,
    /// The scriptPubKeys, in hex, of the vaults that the operator has compared.
    vaults: Vec<String>,
    /// Two RPC servers run by different people.
    stellar_rpc: [String; 2],
    #[serde(default = "testnet")]
    passphrase: String,
    /// Two Esplora servers or nodes.
    bitcoin: [String; 2],
    #[serde(default = "signet")]
    bitcoin_genesis: String,
    /// Where the journals go.
    state_dir: PathBuf,
    /// The longest pause before it looks at the same thing again.
    #[serde(default = "interval")]
    interval_seconds: u64,
    #[serde(default)]
    policy: Policy,
    /// Vaults on other networks.
    #[serde(default)]
    routes: Vec<RouteConfig>,
    /// The escrow for Thruput.
    #[serde(default)]
    thruput: Option<ThruputConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThruputConfig {
    /// The escrow contract on Stellar, `C...`.
    escrow: String,
    /// 32 bytes in hex: the hash of the network, and our contract there.
    network: String,
    bridge: String,
    /// Servers of Thruput, run by different people. All have to say the same. One is enough, because the test network
    /// has no second public one.
    rpc: Vec<String>,
    #[serde(default)]
    policy: thruput::Limits,
}

/// The escrow with all sources of its two chains.
struct Crossing {
    served: thruput::Served,
    holds: [LiveHold; 2],
    sources: Vec<Bridge>,
}

impl Crossing {
    fn open(config: ThruputConfig, stellar: &Network, urls: [&String; 2]) -> Result<Self, String> {
        let name = &config.escrow;
        let Ok(ScAddress::Contract(escrow)) = scval::parse_address(name) else {
            return Err(format!("{name} is not a contract address"));
        };
        let word = |text| relay::word(text).ok_or("network and bridge are 32 bytes in hex");
        let route = toketoke_chains::thruput::Route {
            stellar: stellar.0,
            network: word(&config.network)?,
            bridge: word(&config.bridge)?,
        };
        if config.rpc.is_empty() {
            return Err("thruput needs at least one rpc".into());
        }
        if BTreeSet::from_iter(&config.rpc).len() < config.rpc.len() {
            return Err("the sources of a chain have to be different ones".into());
        }
        let open =
            |url: &String| Bridge::new(url, &route.bridge).map_err(|e| format!("{name}: {e}"));
        Ok(Crossing {
            holds: urls.map(|url| LiveHold::new(url, name)),
            sources: config.rpc.iter().map(open).collect::<Result<_, _>>()?,
            served: thruput::Served {
                escrow: config.escrow,
                id: escrow.0.0,
                route,
                limits: config.policy,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteConfig {
    kind: Kind,
    /// The gateway contract, `C...`.
    gateway: String,
    /// 32 bytes in hex, as is `vault`.
    network: String,
    vault: String,
    /// Hex, empty for the native coin.
    coin: String,
    /// Block in which the vault was made, or an earlier one.
    start: u64,
    /// Two servers of the network, run by different people.
    rpc: [String; 2],
    #[serde(default)]
    policy: Overrides,
    /// Hashes, in hex, of the groups of guardians that the operator has compared.
    #[serde(default)]
    groups: Vec<String>,
    /// The same for groups that the recovery holders are expected to name.
    #[serde(default)]
    expected_recovery: Vec<String>,
}

/// One vault with both sources of its two chains.
struct Way {
    served: Served,
    gates: [LiveGate; 2],
    vaults: [Box<dyn Courier>; 2],
}

impl Way {
    fn open(config: RouteConfig, stellar: &Network, urls: [&String; 2]) -> Result<Self, String> {
        let name = &config.gateway;
        let Ok(ScAddress::Contract(gateway)) = scval::parse_address(name) else {
            return Err(format!("{name} is not a contract address"));
        };
        let word = |text| relay::word(text).ok_or("network and vault are 32 bytes in hex");
        let route = Route {
            stellar: stellar.0,
            gateway: gateway.0.0,
            network: word(&config.network)?,
            vault: word(&config.vault)?,
            coin: hex::decode(&config.coin).map_err(|_| "coin is not hex")?,
        };
        let hashes = |list: &[String]| list.iter().map(|t| relay::word(t)).collect::<Option<_>>();
        let hashes = |list| hashes(list).ok_or("a hash of groups is 32 bytes in hex");
        let (groups, recovery) = (hashes(&config.groups)?, hashes(&config.expected_recovery)?);
        if config.rpc[0] == config.rpc[1] {
            return Err("the two sources of a chain have to be two".into());
        }
        let open = |url| {
            vault::open(config.kind, url, route.clone(), config.start, None)
                .map_err(|e| format!("{name}: {e}"))
        };
        let vaults = [open(&config.rpc[0])?, open(&config.rpc[1])?];
        Ok(Way {
            gates: urls.map(|url| LiveGate::new(url, name)),
            vaults,
            served: Served {
                limits: Limits::new(config.kind, config.policy),
                gateway: config.gateway,
                route,
                groups,
                recovery,
            },
        })
    }

    fn vaults(&self) -> [&dyn Courier; 2] {
        [&*self.vaults[0], &*self.vaults[1]]
    }
}

fn testnet() -> String {
    TESTNET.into()
}

fn signet() -> String {
    SIGNET_GENESIS.into()
}

fn interval() -> u64 {
    20
}

/// What the loops of all networks share.
struct Guardian {
    home: Home,
    policy: Policy,
    ledgers: [Live; 2],
    bitcoins: [Source; 2],
    server: Server,
    ways: Vec<Arc<Way>>,
    crossing: Option<Arc<Crossing>>,
    /// Locked to read the journals and to sign, and never while something waits for a server.
    keys: Mutex<Vec<(Identity, Journal)>>,
    /// Only operators attest deposits of Bitcoin.
    has_operator: bool,
    /// The longest pause before the same thing is looked at again.
    longest: Duration,
}

impl Guardian {
    /// Asks the server again and again what there is to look at.
    async fn ask(self: Arc<Self>, tell: watch::Sender<Arc<Work>>) {
        let (mut pace, mut trouble) = (Pace::new(self.longest), String::new());
        loop {
            match self.server.work().await {
                Ok(work) => {
                    trouble.clear();
                    self.strangers(&work, &mut pace).await;
                    tell.send_replace(Arc::new(work));
                }
                Err(e) if e != trouble => {
                    println!("server: {e}");
                    trouble = e;
                }
                Err(_) => {}
            }
            tokio::time::sleep(pace.ask()).await;
        }
    }

    /// Goes through the work of one network whenever the server was asked, `None` being Bitcoin. Each has a loop of its
    /// own, so that a server that hangs holds up nothing else.
    async fn follow(self: Arc<Self>, way: Option<Arc<Way>>, mut told: watch::Receiver<Arc<Work>>) {
        let mut pace = Pace::new(self.longest);
        while told.changed().await.is_ok() {
            let work = Arc::clone(&told.borrow_and_update());
            match &way {
                Some(way) => self.vault(way, &work, &mut pace).await,
                None => self.bitcoin(&work, &mut pace).await,
            }
        }
    }

    /// The same for Thruput.
    async fn cross(self: Arc<Self>, crossing: Arc<Crossing>, mut told: watch::Receiver<Arc<Work>>) {
        let mut pace = Pace::new(self.longest);
        while told.changed().await.is_ok() {
            let work = Arc::clone(&told.borrow_and_update());
            let ours = |b: &&relay::Burn| b.escrow == crossing.served.escrow;
            let burns = work.burns.iter().filter(ours).map(|wanted| {
                let name = format!("Thruput burn {}", wanted.number);
                Item::new(&name, wanted, || self.burn(&crossing, wanted))
            });
            pace.round(burns.collect()).await;
        }
    }

    /// Looks at the keys of a vault again and again. It gives a sign of life when it is time for one, and repeats every
    /// hour what the operator has to know. Guardians sign together only if all of them look within one `ORDER_PERIOD`.
    async fn watch(self: Arc<Self>, way: Arc<Way>) {
        let (mut said, mut at) = (String::new(), Instant::now());
        loop {
            let says = self.look_at_keys(&way).await;
            if says != said || at.elapsed() >= REMIND {
                (said, at) = (says, Instant::now());
                for line in said.lines() {
                    println!("keys of {}: {line}", way.served.gateway);
                }
            }
            tokio::time::sleep((self.longest * 30).min(WATCH)).await;
        }
    }

    /// One line for everything that there is to say.
    async fn look_at_keys(&self, way: &Way) -> String {
        let read = keys::read(&way.gates, way.vaults(), &way.served).await;
        let (found, now) = match read.and_then(on_time) {
            Ok(read) => read,
            Err(refusal) => return refused(refusal),
        };
        let mut lines = match keys::warnings(&way.served, &found) {
            Ok(lines) => lines,
            Err(refusal) => return refused(refusal),
        };
        let mut signed = Vec::new();
        for (identity, _) in self.keys.lock().await.iter() {
            let s = keys::sign_life(identity, &way.served, &found, now).transpose();
            signed.extend(s.map(|s| {
                s.map(|s| LifeSignature {
                    gateway: &way.served.gateway,
                    guardian_set: s.set,
                    expiry: s.expiry,
                    guardian: hex::encode(s.guardian),
                    signature: hex::encode(s.signature),
                })
            }));
        }
        if !signed.is_empty() {
            let outcome = self.hand_in("route-lives", "signed", signed).await;
            lines.push(format!("sign of life: {}", outcome.unwrap_or_else(|e| e)));
        }
        lines.join("\n")
    }

    async fn bitcoin(&self, work: &Work, pace: &mut Pace) {
        let deposits = work.deposits.iter().filter(|_| self.has_operator);
        let deposits = deposits.map(|wanted| {
            let name = format!("deposit {}:{}", wanted.txid, wanted.vout);
            Item::new(&name, wanted, || self.deposit(wanted))
        });
        let payouts = work.orders.iter().map(|order| {
            let name = format!("payout {order}");
            Item::new(&name, order, || self.payout(order))
        });
        pace.round(turns(deposits, payouts).collect()).await;
    }

    async fn vault(&self, way: &Way, work: &Work, pace: &mut Pace) {
        let gateway = &way.served.gateway;
        let credits = work.credits.iter().filter(|w| w.gateway == *gateway);
        let credits = credits.map(|wanted| {
            let name = format!("{} deposit {}", wanted.asset, wanted.id);
            Item::new(&name, wanted, || self.credit(way, wanted))
        });
        let releases = work.releases.iter().filter(|w| w.gateway == *gateway);
        let releases = releases.map(|wanted| {
            let name = format!("{} withdrawal {}", wanted.asset, wanted.id);
            Item::new(&name, wanted, || self.release(way, wanted))
        });
        let sweeps = work.sweeps.iter().filter(|w| w.gateway == *gateway);
        let sweeps = sweeps.map(|wanted| {
            let name = format!("{} sweep {}", wanted.asset, wanted.commit);
            Item::new(&name, wanted, || self.sweep(way, wanted))
        });
        pace.round(turns(turns(sweeps, credits), releases).collect())
            .await;
    }

    /// Names the vaults that the server has and the settings do not.
    async fn strangers(&self, work: &Work, pace: &mut Pace) {
        let credits = work.credits.iter().map(|w| &w.gateway);
        let releases = work.releases.iter().map(|w| &w.gateway);
        let sweeps = work.sweeps.iter().map(|w| &w.gateway);
        let unknown = |gateway: &&String| self.ways.iter().all(|w| w.served.gateway != **gateway);
        let named = credits.chain(releases).chain(sweeps).filter(unknown);
        let named = named.map(|gateway| (format!("gateway {gateway}"), gateway));
        let escrow = self.crossing.as_ref().map(|c| &c.served.escrow);
        let burns = work.burns.iter().map(|b| &b.escrow);
        let burns = burns.filter(|named| Some(*named) != escrow);
        let burns = burns.map(|escrow| (format!("escrow {escrow}"), escrow));
        let named = named.chain(burns).map(|(name, address)| {
            let refusal = || async { Err("refused: it is not in the settings".into()) };
            Item::new(&name, address, refusal)
        });
        pace.round(named.collect()).await;
    }

    async fn deposit(&self, wanted: &relay::Deposit) -> Outcome {
        let (at, terms) = wanted.parse().ok_or(OTHER_FORM)?;
        let facts = deposit::agreed(
            &self.ledgers,
            &self.bitcoins,
            &self.home,
            &self.policy,
            at,
            &terms,
        )
        .await;
        let (facts, now) = facts.and_then(on_time).map_err(refused)?;
        let mut signed = Vec::new();
        for (identity, journal) in self.keys.lock().await.iter_mut() {
            if identity.role == Role::Operator {
                let s = deposit::sign(identity, journal, &self.home, &self.policy, &facts, now);
                signed.push(s.map(|s| Attestation {
                    txid: &wanted.txid,
                    vout: wanted.vout,
                    guardian_set: s.guardian_set,
                    expiry: s.expiry,
                    key: hex::encode(s.key),
                    signature: hex::encode(s.signature),
                }));
            }
        }
        self.hand_in("attestations", "attested", signed).await
    }

    async fn payout(&self, order: &str) -> Outcome {
        let txid = order.parse().map_err(|_| OTHER_FORM)?;
        let plan = payout::agreed(
            &self.ledgers,
            &self.bitcoins,
            &self.home,
            &self.policy,
            txid,
        )
        .await;
        let (plan, now) = plan.and_then(on_time).map_err(refused)?;
        // Only this loop signs payouts, so what the journals say of them is still true below.
        let journals = self.keys.lock().await;
        let earlier: Vec<_> = journals
            .iter()
            .map(|(_, journal)| payout::earlier(journal, &plan))
            .collect();
        drop(journals);
        let mut dead = Vec::new();
        for transactions in &earlier {
            dead.push(payout::dead(&self.ledgers, &self.bitcoins, transactions).await);
        }
        let mut signed = Vec::new();
        for ((identity, journal), dead) in self.keys.lock().await.iter_mut().zip(&dead) {
            let s = payout::sign(identity, journal, &self.policy, &plan, now, dead);
            signed.push(s.map(|signatures| Signatures {
                order,
                key: hex::encode(identity.bitcoin_public()),
                signatures: signatures.iter().map(hex::encode).collect(),
            }));
        }
        self.hand_in("signatures", "signed", signed).await
    }

    async fn sweep(&self, way: &Way, wanted: &relay::Sweep) -> Outcome {
        let commit = relay::word(&wanted.commit).ok_or(OTHER_FORM)?;
        let terms = terms(&wanted.terms)?;
        let facts = route::sweep(&way.gates, way.vaults(), &way.served, commit, terms).await;
        let (facts, now) = facts.and_then(on_time).map_err(refused)?;
        let mut signed = Vec::new();
        for (identity, _) in self.keys.lock().await.iter() {
            let s = route::sign_sweep(identity, &way.served, &facts, now);
            signed.push(s.map(|s| SweepSignature {
                asset: &wanted.asset,
                commit: &wanted.commit,
                guardian_set: s.set,
                expiry: s.expiry,
                guardian: hex::encode(s.guardian),
                signature: hex::encode(s.signature),
            }));
        }
        self.hand_in("route-sweeps", "signed", signed).await
    }

    async fn credit(&self, way: &Way, wanted: &relay::Credit) -> Outcome {
        let asked = Wanted {
            id: relay::word(&wanted.id).ok_or(OTHER_FORM)?,
            tx: &wanted.tx,
            terms: terms(&wanted.terms)?,
        };
        let facts = route::credit(&way.gates, way.vaults(), &way.served, &self.policy, asked).await;
        let (facts, now) = facts.and_then(on_time).map_err(refused)?;
        let mut signed = Vec::new();
        for (identity, journal) in self.keys.lock().await.iter_mut() {
            let s = route::attest(identity, journal, &way.served, &facts, now);
            signed.push(s.map(|s| RouteAttestation {
                asset: &wanted.asset,
                id: &wanted.id,
                guardian_set: s.guardian_set,
                expiry: s.expiry,
                key: hex::encode(s.key),
                signature: hex::encode(s.signature),
            }));
        }
        self.hand_in("route-attestations", "attested", signed).await
    }

    async fn release(&self, way: &Way, wanted: &relay::Release) -> Outcome {
        let id = relay::word(&wanted.id).ok_or(OTHER_FORM)?;
        let release = route::release(&way.gates, way.vaults(), &way.served, id).await;
        let (release, now) = release.and_then(on_time).map_err(refused)?;
        let mut signed = Vec::new();
        for (identity, journal) in self.keys.lock().await.iter_mut() {
            let s = route::sign(identity, journal, &way.served, &release, now);
            signed.push(s.map(|s| RouteSignature {
                asset: &wanted.asset,
                id: &wanted.id,
                guardian_set: s.set,
                guardian: hex::encode(s.guardian),
                signature: hex::encode(s.signature),
            }));
        }
        self.hand_in("route-signatures", "signed", signed).await
    }

    async fn burn(&self, crossing: &Crossing, wanted: &relay::Burn) -> Outcome {
        let (holds, sources) = (&crossing.holds, &crossing.sources);
        let served = &crossing.served;
        let owed = thruput::owed(holds, sources, served, &self.policy, wanted.number).await;
        let (owed, now) = owed.and_then(on_time).map_err(refused)?;
        let mut signed = Vec::new();
        for (identity, journal) in self.keys.lock().await.iter_mut() {
            let s = thruput::attest(identity, journal, served, &owed, now);
            signed.push(s.map(|s| BurnAttestation {
                escrow: &wanted.escrow,
                number: wanted.number,
                guardian_set: s.guardian_set,
                expiry: s.expiry,
                key: hex::encode(s.key),
                signature: hex::encode(s.signature),
            }));
        }
        self.hand_in("burn-attestations", "attested", signed).await
    }

    /// Gives the server what the keys signed. Says what became of all of them, each thing once.
    async fn hand_in<T: Serialize>(
        &self,
        to: &str,
        done: &str,
        signed: Vec<Result<T, Refusal>>,
    ) -> Outcome {
        let (mut all, mut said) = (true, BTreeSet::new());
        for body in signed {
            let taken = match body {
                Ok(body) => {
                    let taken = self.server.hand_in(to, &body).await;
                    taken.map_err(|e| format!("not accepted by the server: {e}"))
                }
                Err(refusal) => Err(refused(refusal)),
            };
            all &= taken.is_ok();
            said.insert(taken.map_or_else(|e| e, |()| done.into()));
        }
        let said = Vec::from_iter(said).join(", ");
        if all { Ok(said) } else { Err(said) }
    }
}

fn terms(wanted: &RouteTerms) -> Result<Terms<'_>, String> {
    wanted.parse().ok_or_else(|| OTHER_FORM.into())
}

fn refused(refusal: Refusal) -> String {
    format!("refused: {refusal}")
}

/// Passes on what the sources gave if their time is also this machine's.
fn on_time<T>((found, now): (T, u64)) -> Result<(T, u64), Refusal> {
    let own = SystemTime::now().duration_since(UNIX_EPOCH);
    toketoke_guardian::check_own_clock(now, own.map_or(0, |d| d.as_secs()))?;
    Ok((found, now))
}

/// Asks until there is an answer. A guardian often starts together with its machine, before the servers can be reached,
/// and perhaps nobody is there to start it again.
async fn answer<T, E: Display>(ask: impl AsyncFn() -> Result<T, E>) -> T {
    loop {
        match ask().await {
            Ok(answer) => return answer,
            Err(e) => eprintln!("{e}, asking again"),
        }
        tokio::time::sleep(AGAIN).await;
    }
}

fn read_config(path: &str) -> Result<Config, String> {
    let text = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let config: Config = serde_json::from_slice(&text).map_err(|e| format!("{path}: {e}"))?;
    if config.stellar_rpc[0] == config.stellar_rpc[1] || config.bitcoin[0] == config.bitcoin[1] {
        return Err("the two sources of a chain have to be two".into());
    }
    Ok(config)
}

async fn start() -> Result<Guardian, String> {
    let usage = "usage: toketoke-guardian --config <file> --identity <file> [--identity <file>]...";
    let mut args = std::env::args().skip(1);
    let (mut config, mut identities) = (None, Vec::new());
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(usage)?;
        match flag.as_str() {
            "--config" => config = Some(value),
            "--identity" => identities.push(value),
            _ => return Err(usage.into()),
        }
    }
    let path = config.filter(|_| !identities.is_empty()).ok_or(usage)?;
    let config = read_config(&path)?;

    let vaults = config
        .vaults
        .iter()
        .map(|text| {
            let mut spk = [0; 34];
            hex::decode_to_slice(text, &mut spk).map(|()| spk)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "each of vaults is the 34 bytes of a scriptPubKey in hex")?;
    if vaults.is_empty() {
        return Err("vaults has to name at least one vault".into());
    }

    let genesis: BlockHash = config
        .bitcoin_genesis
        .parse()
        .map_err(|_| "bitcoin_genesis is not a block hash")?;
    std::fs::create_dir_all(&config.state_dir).map_err(|e| e.to_string())?;
    let mut keys = Vec::new();
    for path in identities {
        let identity = Identity::load(Path::new(&path))?;
        let complete = identity.message.is_some() && identity.attestation.is_some();
        if !config.routes.is_empty() && !complete {
            return Err(format!(
                "{path}: with routes, every identity needs an attestation_key and a message_key"
            ));
        }
        if config.thruput.is_some() && identity.attestation.is_none() {
            return Err(format!(
                "{path}: with thruput, every identity needs an attestation_key"
            ));
        }
        let file = config
            .state_dir
            .join(format!("{}.json", hex::encode(identity.bitcoin_public())));
        let journal = Journal::open(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        keys.push((identity, journal));
    }

    let urls = config.stellar_rpc.each_ref();
    let ledgers = urls.map(|url| Live::new(url, &config.bridge));
    for ledger in &ledgers {
        let network = answer(async || ledger.passphrase().await).await;
        if network != config.passphrase {
            return Err(format!("a Stellar source is on the network {network:?}"));
        }
    }
    let bitcoins = config.bitcoin.each_ref().map(|url| Source::from_url(url));
    for source in &bitcoins {
        if answer(async || source.block_hash(0).await).await != genesis {
            return Err("a Bitcoin source is on another network".into());
        }
    }

    let stellar = Network::new(&config.passphrase);
    let urls = config.stellar_rpc.each_ref();
    let ways = config
        .routes
        .into_iter()
        .map(|route| Way::open(route, &stellar, urls).map(Arc::new))
        .collect::<Result<_, _>>()?;

    let crossing = config.thruput.map(|c| Crossing::open(c, &stellar, urls));
    let crossing = crossing.transpose()?.map(Arc::new);

    let home = Home {
        bridge: config.bridge,
        stellar,
        bitcoin: genesis.to_byte_array(),
        vaults,
    };
    let server = Server::new(&config.server);
    Ok(Guardian {
        home,
        policy: config.policy,
        ledgers,
        bitcoins,
        server,
        ways,
        crossing,
        has_operator: keys.iter().any(|(i, _)| i.role == Role::Operator),
        keys: Mutex::new(keys),
        longest: Duration::from_secs(config.interval_seconds.max(1)),
    })
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some("keys") {
        return match hand::run(std::env::args().skip(2)).await {
            Ok(said) => {
                println!("{said}");
                std::process::ExitCode::SUCCESS
            }
            Err(why) => {
                eprintln!("{why}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    let guardian = match start().await {
        Ok(started) => Arc::new(started),
        Err(why) => {
            eprintln!("{why}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let keys = guardian.keys.lock().await.len();
    println!("guarding {} with {keys} keys", guardian.home.bridge);
    let (tell, told) = watch::channel(Arc::default());
    let mut loops = JoinSet::new();
    for way in guardian.ways.iter().cloned() {
        loops.spawn(Arc::clone(&guardian).watch(way));
    }
    for way in guardian.ways.iter().cloned().map(Some).chain([None]) {
        loops.spawn(Arc::clone(&guardian).follow(way, told.clone()));
    }
    if let Some(crossing) = guardian.crossing.clone() {
        loops.spawn(Arc::clone(&guardian).cross(crossing, told.clone()));
    }
    loops.spawn(guardian.ask(tell));
    // They go on for ever. If one breaks, all end and the machine starts them again: a guardian that has silently given
    // up one network would be missed too late.
    loops.join_next().await;
    std::process::ExitCode::FAILURE
}
