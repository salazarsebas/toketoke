//! Everything comes from the environment.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;

use crate::model::Bitcoin;

pub struct Config {
    pub bitcoin: Bitcoin,
    pub database_url: String,
    pub database_connections: u32,
    pub bind: SocketAddr,
    pub run_api: bool,
    pub run_worker: bool,
    pub web_dir: Option<PathBuf>,
    /// Take the caller's address from `X-Forwarded-For`, for a service behind a proxy.
    pub trust_proxy: bool,
    /// Writing requests one address may make in a minute.
    pub writes_per_minute: u32,
    /// Reading requests one address may make in a minute.
    pub reads_per_minute: u32,
    /// Extra origins the website may connect to, space separated.
    pub connect_sources: String,
    /// How old an answer of the relay's work list may be.
    pub relay_cache: Duration,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
    }

    pub fn from(get: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let roles = get("ROLES").unwrap_or_else(|| "api,worker".into());
        let port: u16 = parse(&get, "PORT", 8080)?;
        let bind = match get("BIND") {
            Some(v) => v.parse().context("BIND is not an address with a port")?,
            None => SocketAddr::from(([0, 0, 0, 0], port)),
        };
        Ok(Self {
            bitcoin: parse(&get, "BITCOIN_NETWORK", Bitcoin::Signet)?,
            database_url: get("DATABASE_URL").context("DATABASE_URL is not set")?,
            database_connections: parse(&get, "DATABASE_CONNECTIONS", 8)?,
            bind,
            run_api: roles.split(',').any(|r| r.trim() == "api"),
            run_worker: roles.split(',').any(|r| r.trim() == "worker"),
            web_dir: get("WEB_DIR").map(PathBuf::from),
            trust_proxy: parse(&get, "TRUST_PROXY", false)?,
            writes_per_minute: parse(&get, "WRITES_PER_MINUTE", 60)?,
            reads_per_minute: parse(&get, "READS_PER_MINUTE", 600)?,
            connect_sources: origins(&get)?,
            relay_cache: Duration::from_millis(parse(&get, "RELAY_CACHE_MS", 3_000)?),
        })
    }
}

/// They become part of the website's security policy, where any other character could change it.
fn origins(get: &impl Fn(&str) -> Option<String>) -> anyhow::Result<String> {
    let value = get("CONNECT_SOURCES").unwrap_or_default();
    let good = |origin: &str| {
        origin.split_once("://").is_some_and(|(scheme, host)| {
            matches!(scheme, "https" | "http" | "wss" | "ws")
                && !host.is_empty()
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))
        })
    };
    anyhow::ensure!(
        value.split(' ').filter(|o| !o.is_empty()).all(good),
        "CONNECT_SOURCES has an unusable value"
    );
    Ok(value)
}

fn parse<T: std::str::FromStr>(
    get: &impl Fn(&str) -> Option<String>,
    name: &str,
    default: T,
) -> anyhow::Result<T> {
    match get(name) {
        Some(v) => v
            .parse()
            .ok()
            .with_context(|| format!("{name} has an unusable value")),
        None => Ok(default),
    }
}
