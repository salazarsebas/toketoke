//! `toketoke-guardian --config guardian.json --identity operator-1.json [--identity ...]`

use std::{
    collections::{BTreeSet, HashMap},
    fmt::Display,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use toketoke_chains::{
    btc::{
        Chain, Source,
        bitcoin::{BlockHash, Txid, hashes::Hash},
    },
    scval,
    stellar::{Network, xdr::ScAddress},
    vault::{self, Courier, Kind, Route},
};
use toketoke_guardian::{
    Identity, Journal, Live, LiveGate, Pace, Policy, Refusal, Role,
    deposit::{self, Home},
    payout,
    relay::{self, Attestation, RouteAttestation, RouteSignature, Server, Signatures, Work},
    route::{self, Limits, Overrides, Served, Wanted},
};

/// Pause before a server that did not answer at the start is asked again.
const AGAIN: Duration = Duration::from_secs(2);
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

struct Guardian {
    home: Home,
    policy: Policy,
    ledgers: [Live; 2],
    bitcoins: [Source; 2],
    server: Server,
    ways: Vec<Way>,
    keys: Vec<(Identity, Journal)>,
    pace: Pace,
    /// The last thing said about each item, so that the log repeats nothing.
    said: HashMap<String, String>,
}

/// What came of looking at an item, for the log. `Ok` if every key signed and the server took it.
type Outcome = Result<String, String>;

impl Guardian {
    fn say(&mut self, item: &str, what: String) {
        if self.said.get(item) != Some(&what) {
            println!("{item}: {what}");
            self.said.insert(item.into(), what);
        }
    }

    fn is_due(&self, item: &str) -> bool {
        self.pace.is_due(item, Instant::now())
    }

    fn looked(&mut self, item: &str, outcome: Outcome) {
        self.pace.looked(item, outcome.is_ok(), Instant::now());
        self.say(item, outcome.unwrap_or_else(|refusal| refusal));
    }

    async fn pass(&mut self, work: &Work) {
        self.pace.forget(Instant::now());
        for wanted in &work.deposits {
            if !self.keys.iter().any(|(i, _)| i.role == Role::Operator) {
                break;
            }
            let item = format!("deposit {}:{}", wanted.txid, wanted.vout);
            if !self.is_due(&item) {
                continue;
            }
            let Some((at, terms)) = wanted.parse() else {
                self.looked(&item, Err(OTHER_FORM.into()));
                continue;
            };
            let facts = deposit::agreed(
                &self.ledgers,
                &self.bitcoins,
                &self.home,
                &self.policy,
                at,
                &terms,
            )
            .await;
            let (facts, now) = match facts.and_then(on_time) {
                Ok(found) => found,
                Err(refusal) => {
                    self.looked(&item, Err(format!("refused: {refusal}")));
                    continue;
                }
            };
            let mut outcome = Vec::new();
            for (identity, journal) in &mut self.keys {
                if identity.role != Role::Operator {
                    continue;
                }
                match deposit::sign(identity, journal, &self.home, &self.policy, &facts, now) {
                    Ok(s) => {
                        let body = Attestation {
                            txid: &wanted.txid,
                            vout: wanted.vout,
                            guardian_set: s.guardian_set,
                            expiry: s.expiry,
                            key: hex::encode(s.key),
                            signature: hex::encode(s.signature),
                        };
                        match self.server.hand_in("attestations", &body).await {
                            Ok(()) => outcome.push(Ok("attested")),
                            Err(e) => outcome.push(Err(format!("not accepted by the server: {e}"))),
                        }
                    }
                    Err(refusal) => outcome.push(Err(format!("refused: {refusal}"))),
                }
            }
            self.looked(&item, together(outcome));
        }

        for order in &work.orders {
            let item = format!("payout {order}");
            if !self.is_due(&item) {
                continue;
            }
            let Ok(txid) = order.parse::<Txid>() else {
                self.looked(&item, Err(OTHER_FORM.into()));
                continue;
            };
            let plan = payout::agreed(
                &self.ledgers,
                &self.bitcoins,
                &self.home,
                &self.policy,
                txid,
            )
            .await;
            let (plan, now) = match plan.and_then(on_time) {
                Ok(found) => found,
                Err(refusal) => {
                    self.looked(&item, Err(format!("refused: {refusal}")));
                    continue;
                }
            };
            let mut outcome = Vec::new();
            for (identity, journal) in &mut self.keys {
                let earlier = payout::earlier(journal, &plan);
                let dead = payout::dead(&self.ledgers, &self.bitcoins, &earlier).await;
                match payout::sign(identity, journal, &self.policy, &plan, now, &dead) {
                    Ok(signatures) => {
                        let body = Signatures {
                            order,
                            key: hex::encode(identity.bitcoin_public()),
                            signatures: signatures.iter().map(hex::encode).collect(),
                        };
                        match self.server.hand_in("signatures", &body).await {
                            Ok(()) => outcome.push(Ok("signed")),
                            Err(e) => outcome.push(Err(format!("not accepted by the server: {e}"))),
                        }
                    }
                    Err(refusal) => outcome.push(Err(format!("refused: {refusal}"))),
                }
            }
            self.looked(&item, together(outcome));
        }

        for wanted in &work.credits {
            let item = format!("{} deposit {}", wanted.asset, wanted.id);
            if self.is_due(&item) {
                let outcome = self.credit(wanted).await;
                self.looked(&item, outcome);
            }
        }
        for wanted in &work.releases {
            let item = format!("{} withdrawal {}", wanted.asset, wanted.id);
            if self.is_due(&item) {
                let outcome = self.release(wanted).await;
                self.looked(&item, outcome);
            }
        }
    }

    /// What to say about a deposit of a vault after looking at it.
    async fn credit(&mut self, wanted: &relay::Credit) -> Outcome {
        let Some(way) = self
            .ways
            .iter()
            .find(|w| w.served.gateway == wanted.gateway)
        else {
            return Err("refused: its gateway is not in the settings".into());
        };
        let Some(id) = relay::word(&wanted.id) else {
            return Err(OTHER_FORM.into());
        };
        let asked = Wanted {
            id,
            tx: &wanted.tx,
            to: &wanted.to,
            salt: wanted.salt,
        };
        let facts = route::credit(&way.gates, way.vaults(), &way.served, &self.policy, asked).await;
        let (facts, now) = match facts.and_then(on_time) {
            Ok(found) => found,
            Err(refusal) => return Err(format!("refused: {refusal}")),
        };
        let mut outcome = Vec::new();
        for (identity, journal) in &mut self.keys {
            match route::attest(identity, journal, &way.served, &facts, now) {
                Ok(s) => {
                    let body = RouteAttestation {
                        asset: &wanted.asset,
                        id: &wanted.id,
                        guardian_set: s.guardian_set,
                        expiry: s.expiry,
                        key: hex::encode(s.key),
                        signature: hex::encode(s.signature),
                    };
                    match self.server.hand_in("route-attestations", &body).await {
                        Ok(()) => outcome.push(Ok("attested")),
                        Err(e) => outcome.push(Err(format!("not accepted by the server: {e}"))),
                    }
                }
                Err(refusal) => outcome.push(Err(format!("refused: {refusal}"))),
            }
        }
        together(outcome)
    }

    async fn release(&mut self, wanted: &relay::Release) -> Outcome {
        let Some(way) = self
            .ways
            .iter()
            .find(|w| w.served.gateway == wanted.gateway)
        else {
            return Err("refused: its gateway is not in the settings".into());
        };
        let Some(id) = relay::word(&wanted.id) else {
            return Err(OTHER_FORM.into());
        };
        let release = route::release(&way.gates, way.vaults(), &way.served, id).await;
        let (release, now) = match release.and_then(on_time) {
            Ok(found) => found,
            Err(refusal) => return Err(format!("refused: {refusal}")),
        };
        let mut outcome = Vec::new();
        for (identity, journal) in &mut self.keys {
            match route::sign(identity, journal, &way.served, &release, now) {
                Ok((guardian, signature)) => {
                    let body = RouteSignature {
                        asset: &wanted.asset,
                        id: &wanted.id,
                        guardian: hex::encode(guardian),
                        signature: hex::encode(signature),
                    };
                    match self.server.hand_in("route-signatures", &body).await {
                        Ok(()) => outcome.push(Ok("signed")),
                        Err(e) => outcome.push(Err(format!("not accepted by the server: {e}"))),
                    }
                }
                Err(refusal) => outcome.push(Err(format!("refused: {refusal}"))),
            }
        }
        together(outcome)
    }
}

/// What the keys did, each thing once.
fn together(keys: Vec<Result<&str, String>>) -> Outcome {
    let signed = keys.iter().all(Result::is_ok);
    let said = keys
        .into_iter()
        .map(|key| key.map_or_else(|refusal| refusal, String::from));
    let said = said.collect::<BTreeSet<_>>();
    let said = Vec::from_iter(said).join(", ");
    if signed { Ok(said) } else { Err(said) }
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
    let text = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let config: Config = serde_json::from_slice(&text).map_err(|e| format!("{path}: {e}"))?;
    if config.stellar_rpc[0] == config.stellar_rpc[1] || config.bitcoin[0] == config.bitcoin[1] {
        return Err("the two sources of a chain have to be two".into());
    }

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
        .map(|route| Way::open(route, &stellar, urls))
        .collect::<Result<_, _>>()?;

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
        keys,
        pace: Pace::new(Duration::from_secs(config.interval_seconds.max(1))),
        said: HashMap::new(),
    })
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let mut guardian = match start().await {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return std::process::ExitCode::FAILURE;
        }
    };
    println!(
        "guarding {} with {} keys",
        guardian.home.bridge,
        guardian.keys.len()
    );
    loop {
        match guardian.server.work().await {
            Ok(work) => guardian.pass(&work).await,
            Err(e) => guardian.say("server", e),
        }
        tokio::time::sleep(guardian.pace.ask()).await;
    }
}
