//! One signed POST for each change of a transfer's status, to the address given when it was created.
//!
//! The database writes a row with the change itself, so none is lost when the server dies. Delivery is a task of its
//! own with short timeouts and a limit, so that a receiver that is slow or gone holds up nothing of the bridge. The
//! address comes from a stranger: only public https is reached, and only at the very address that was checked.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use reqwest::Url;
use reqwest::dns::{Name, Resolve, Resolving};
use sha2::Sha256;
use sqlx::AssertSqlSafe;
use sqlx::postgres::{PgConnection, PgPool};
use time::OffsetDateTime;
use tokio::sync::watch;
use tokio::task::{Id, JoinSet};
use uuid::Uuid;

use crate::App;
use crate::model::{Context, SELECT, Transfer, public_id};

/// Pauses after each failed attempt, about a day in all. After the last one we give up.
const PAUSES: [u64; 10] = [
    10, 30, 120, 600, 1_800, 3_600, 7_200, 14_400, 21_600, 36_000,
];
/// For the whole of one attempt, the lookup of the name included.
const TIMEOUT: Duration = Duration::from_secs(5);
/// Longer than an attempt takes. The delivery of a server that died is due again after it.
const LEASE: Duration = Duration::from_secs(60);
/// Attempts at the same time, and of those to one host.
const AT_ONCE: usize = 16;
const PER_HOST: usize = 2;
const IDLE: Duration = Duration::from_millis(500);
const LONGEST_URL: usize = 2048;

/// Where a new transfer wants to hear from us.
#[derive(Clone)]
pub struct Hook {
    url: Url,
    secret: [u8; 32],
}

tokio::task_local! {
    /// The webhook of the transfer that this request creates, so that both are stored in one transaction.
    pub static NEW: Option<Hook>;
}

impl Hook {
    /// Refuses what we would never call. The name is only looked up when we call it.
    pub fn new(url: &str) -> Result<Self, &'static str> {
        let url = checked(url)?;
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| "No secret can be made right now.")?;
        Ok(Self { url, secret })
    }

    /// As it is shown to the caller, once.
    pub fn secret(&self) -> String {
        format!("whsec_{}", STANDARD.encode(self.secret))
    }
}

fn checked(url: &str) -> Result<Url, &'static str> {
    if url.len() > LONGEST_URL {
        return Err("At most 2048 characters.");
    }
    let url = Url::parse(url).map_err(|_| "That is no URL.")?;
    if url.scheme() != "https" {
        return Err("Only https.");
    }
    if url.port_or_known_default() != Some(443) {
        return Err("Only port 443.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("No user or password in the URL.");
    }
    match literal(&url) {
        Some(address) if !is_public(address) => Err("Only public addresses."),
        _ if url.host_str().is_none() => Err("That URL has no host."),
        _ => Ok(url),
    }
}

/// The address that a URL names without any lookup.
fn literal(url: &Url) -> Option<IpAddr> {
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// Whether an address belongs to somebody else on the internet. Everything special is refused: ourselves, private and
/// shared networks, link local with the metadata services of clouds, and the version 6 ranges that carry version 4
/// addresses inside.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, d] = address.octets();
    let special = matches!(
        (a, b, c),
        (0 | 10 | 127, ..)
            | (100, 64..=127, _)
            | (169, 254, _)
            | (172, 16..=31, _)
            | (192, 0, 0 | 2)
            | (192, 88, 99)
            | (192, 168, _)
            | (198, 18..=19, _)
            | (198, 51, 100)
            | (203, 0, 113)
            | (224.., ..)
    );
    // Azure answers for the machine itself on an address that looks public.
    !special && (a, b, c, d) != (168, 63, 129, 16)
}

fn public_v6(address: Ipv6Addr) -> bool {
    let [a, b, ..] = address.segments();
    // Only global unicast, 2000::/3. That leaves out loopback, mapped and translated version 4, unique local (the
    // metadata service of AWS is one), link local and multicast.
    a & 0xe000 == 0x2000
        // 2001::/23 with Teredo, documentation, 6to4 and 3fff::/20.
        && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
        && a != 0x2002
        && !(a == 0x3fff && b < 0x1000)
}

/// `v1,` and the HMAC-SHA256 of `id.timestamp.body`, as Standard Webhooks writes it.
pub fn sign(secret: &[u8], id: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("a key of any length");
    mac.update(format!("{id}.{timestamp}.").as_bytes());
    mac.update(body);
    format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes()))
}

/// One attempt. The error is in our own words, for the database and the log, and never has the URL.
#[async_trait]
pub trait Post: Send + Sync {
    async fn post(
        &self,
        url: &str,
        headers: [(&'static str, String); 3],
        body: Vec<u8>,
    ) -> Result<(), String>;
}

type Lookup =
    fn(String) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'static>>;

fn lookup(
    name: String,
) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'static>> {
    Box::pin(async move {
        let found = tokio::net::lookup_host((name, 443)).await?;
        Ok(found.map(|a| a.ip()).collect())
    })
}

/// Looks a name up once and hands the connection only addresses that were checked. Nothing looks it up again.
struct Checked {
    lookup: Lookup,
    allowed: fn(IpAddr) -> bool,
}

impl Resolve for Checked {
    fn resolve(&self, name: Name) -> Resolving {
        let (found, allowed) = ((self.lookup)(name.as_str().to_owned()), self.allowed);
        Box::pin(async move {
            let found = found.await?;
            // One that is not public is enough: a name that points inside is not a receiver.
            if found.is_empty() || !found.iter().all(|a| allowed(*a)) {
                return Err("address refused".into());
            }
            let addresses: Vec<_> = found.into_iter().map(|a| SocketAddr::new(a, 0)).collect();
            Ok(Box::new(addresses.into_iter()) as _)
        })
    }
}

/// The real sender.
pub struct Sender {
    client: reqwest::Client,
    allowed: fn(IpAddr) -> bool,
    url: fn(&str) -> Result<Url, &'static str>,
}

impl Sender {
    pub fn new() -> reqwest::Result<Self> {
        Self::with(lookup, is_public, checked, true, TIMEOUT)
    }

    fn with(
        lookup: Lookup,
        allowed: fn(IpAddr) -> bool,
        url: fn(&str) -> Result<Url, &'static str>,
        https_only: bool,
        timeout: Duration,
    ) -> reqwest::Result<Self> {
        let client = reqwest::Client::builder()
            .https_only(https_only)
            // A redirect would lead to an address that nobody checked.
            .redirect(reqwest::redirect::Policy::none())
            // A proxy would do the lookup and the connection in our place.
            .no_proxy()
            .dns_resolver(Arc::new(Checked { lookup, allowed }))
            // Every attempt resolves and checks again.
            .pool_max_idle_per_host(0)
            .timeout(timeout)
            .user_agent("toketoke-webhook")
            .build()?;
        Ok(Self {
            client,
            allowed,
            url,
        })
    }
}

#[async_trait]
impl Post for Sender {
    async fn post(
        &self,
        url: &str,
        headers: [(&'static str, String); 3],
        body: Vec<u8>,
    ) -> Result<(), String> {
        // Checked again, whatever the database says.
        let url = (self.url)(url).map_err(str::to_owned)?;
        // An address in the URL is connected to without asking the resolver.
        if literal(&url).is_some_and(|a| !(self.allowed)(a)) {
            return Err("address refused".into());
        }
        let mut request = self
            .client
            .post(url)
            .header("content-type", "application/json");
        for (name, value) in headers {
            request = request.header(name, value);
        }
        // Only the status is looked at. The rest of the answer is never read.
        match request.body(body).send().await {
            Ok(response) if response.status().is_success() => Ok(()),
            Ok(response) => Err(format!("HTTP {}", response.status().as_u16())),
            Err(error) => Err(toketoke_chains::reason(error)),
        }
    }
}

/// Stores the webhook of a new transfer. Call in the transaction that stores the transfer, before its first event.
pub async fn register(db: &mut PgConnection, id: Uuid, hook: &Hook) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO webhooks (transfer_id, url, host, secret) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(hook.url.as_str())
        .bind(hook.url.host_str().unwrap_or_default())
        .bind(hook.secret.as_slice())
        .execute(db)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Due {
    transfer_id: Uuid,
    seq: i32,
    attempts: i32,
    url: String,
    host: String,
    secret: Vec<u8>,
}

/// Takes the delivery that waited longest, of a host that is not busy.
async fn claim(db: &PgPool, busy: &[String]) -> sqlx::Result<Option<Due>> {
    sqlx::query_as(
        "UPDATE webhook_deliveries d SET attempts = d.attempts + 1, next_at = now() + $2::float8 * interval '1 second' \
         FROM webhooks w WHERE w.transfer_id = d.transfer_id AND (d.transfer_id, d.seq) = \
         (SELECT p.transfer_id, p.seq FROM webhook_deliveries p JOIN webhooks h USING (transfer_id) \
          WHERE p.next_at <= now() AND h.host <> ALL($1) ORDER BY p.next_at LIMIT 1 FOR UPDATE OF p SKIP LOCKED) \
         RETURNING d.transfer_id, d.seq, d.attempts, w.url, w.host, w.secret",
    )
    .bind(busy)
    .bind(LEASE.as_secs_f64())
    .fetch_optional(db)
    .await
}

/// The transfer as the API showed it after this change.
async fn body(app: &App, due: &Due) -> anyhow::Result<Vec<u8>> {
    let mut transfer: Transfer = sqlx::query_as(AssertSqlSafe(format!("{SELECT} WHERE t.id = $1")))
        .bind(due.transfer_id)
        .fetch_one(&app.db)
        .await?;
    let served = transfer.asset == "btc"
        || app
            .chains
            .routes()
            .iter()
            .any(|r| r.asset() == transfer.asset);
    anyhow::ensure!(served, "the route of this asset is off");
    let (status, step, reason, at): (String, Option<String>, Option<String>, OffsetDateTime) =
        sqlx::query_as(
            "SELECT status, step, reason, at FROM transfer_events WHERE transfer_id = $1 AND seq = $2",
        )
        .bind(due.transfer_id)
        .bind(due.seq)
        .fetch_one(&app.db)
        .await?;
    (transfer.version, transfer.status, transfer.step) = (due.seq, status, step);
    (transfer.reason, transfer.updated_at) = (reason, at);
    let mut context = Context::load(&mut *app.db.acquire().await?, app.config.bitcoin).await?;
    context.routes = app.chains.routes().to_vec();
    Ok(serde_json::to_vec(&context.view(&transfer))?)
}

async fn attempt(app: &App, post: &dyn Post, due: &Due) -> Result<(), String> {
    let body = body(app, due).await.map_err(|error| {
        tracing::warn!(error = format!("{error:#}"), "a webhook cannot be written");
        "we could not write it".to_owned()
    })?;
    // The same for every attempt, so that a receiver can drop what it has seen.
    let id = format!("{}-{}", public_id("tr", due.transfer_id), due.seq);
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let signature = sign(&due.secret, &id, now, &body);
    let headers = [
        ("webhook-id", id),
        ("webhook-timestamp", now.to_string()),
        ("webhook-signature", signature),
    ];
    post.post(&due.url, headers, body).await
}

/// Delivered rows go, failed ones wait for the next attempt or, after the last, for nothing.
async fn deliver(app: App, post: Arc<dyn Post>, due: Due) {
    let stored = match attempt(&app, post.as_ref(), &due).await {
        Ok(()) => sqlx::query(
            "DELETE FROM webhook_deliveries WHERE transfer_id = $1 AND seq = $2 AND attempts = $3",
        )
        .bind(due.transfer_id)
        .bind(due.seq)
        .bind(due.attempts)
        .execute(&app.db)
        .await,
        Err(why) => {
            let pause = usize::try_from(due.attempts - 1)
                .ok()
                .and_then(|n| PAUSES.get(n))
                .and_then(|s| i32::try_from(*s).ok());
            sqlx::query(
                "UPDATE webhook_deliveries SET next_at = now() + $4::integer * interval '1 second', last_error = $5 \
                 WHERE transfer_id = $1 AND seq = $2 AND attempts = $3",
            )
            .bind(due.transfer_id)
            .bind(due.seq)
            .bind(due.attempts)
            .bind(pause)
            .bind(why)
            .execute(&app.db)
            .await
        }
    };
    if let Err(error) = stored {
        // It comes due again after the lease.
        tracing::warn!(%error, "cannot note a webhook delivery");
    }
}

/// The attempts that run.
#[derive(Default)]
struct Running {
    tasks: JoinSet<()>,
    hosts: HashMap<Id, String>,
}

impl Running {
    /// Starts what is due, as far as the limits go.
    async fn fill(&mut self, app: &App, post: &Arc<dyn Post>) -> sqlx::Result<()> {
        while self.tasks.len() < AT_ONCE {
            let mut counts: HashMap<&String, usize> = HashMap::new();
            for host in self.hosts.values() {
                *counts.entry(host).or_default() += 1;
            }
            let busy: Vec<String> = counts
                .into_iter()
                .filter(|(_, n)| *n >= PER_HOST)
                .map(|(host, _)| host.clone())
                .collect();
            let Some(due) = claim(&app.db, &busy).await? else {
                break;
            };
            let host = due.host.clone();
            let task = self.tasks.spawn(deliver(app.clone(), post.clone(), due));
            self.hosts.insert(task.id(), host);
        }
        Ok(())
    }

    /// Waits for one to end. None when none runs.
    async fn next(&mut self) -> Option<()> {
        let id = match self.tasks.join_next_with_id().await? {
            Ok((id, ())) => id,
            Err(error) => error.id(),
        };
        self.hosts.remove(&id);
        Some(())
    }
}

/// Delivers everything that is due now, and returns when it is done.
pub async fn drain(app: &App, post: &Arc<dyn Post>) -> sqlx::Result<()> {
    let mut running = Running::default();
    loop {
        running.fill(app, post).await?;
        if running.next().await.is_none() {
            return Ok(());
        }
    }
}

/// Runs until `stop` turns true. What is cut off then is due again after its lease.
pub async fn serve(app: App, post: Arc<dyn Post>, mut stop: watch::Receiver<bool>) {
    let mut running = Running::default();
    while !*stop.borrow() {
        if let Err(error) = running.fill(&app, &post).await {
            tracing::warn!(%error, "cannot read the webhooks that are due");
        }
        tokio::select! {
            Some(()) = running.next() => {}
            () = tokio::time::sleep(IDLE) => {}
            _ = stop.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests;
