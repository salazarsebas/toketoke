//! Everything around the routes: the website's files, security headers, request ids, access from other origins and
//! the limits on requests.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::App;
use crate::api::problem::{Problem, REQUEST_ID};

/// Guardians write more than a visitor, several of them often from one address.
const RELAY_WRITES_PER_MINUTE: u32 = 600;
/// Wrong signatures. Each costs us several questions to the chains.
const WRONG_SIGNATURES_PER_MINUTE: u32 = 60;
const WINDOW: Duration = Duration::from_secs(60);
/// Addresses remembered before the old windows are dropped.
const REMEMBERED: usize = 10_000;
const BODY_LIMIT: usize = 16 * 1024;
/// The website calls this server, Stellar RPC and Horizon. Wallet extensions reach the page without the network.
const CONNECT: &str =
    "'self' https://soroban-testnet.stellar.org https://horizon-testnet.stellar.org";

/// What is counted apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Read,
    /// Also a look at a transaction, for which we may have to ask a chain.
    Write,
    Relay,
    WrongSignature,
}

impl Kind {
    fn of(method: &Method, path: &str) -> Option<Self> {
        if path.starts_with("/relay/") {
            (*method == Method::POST).then_some(Self::Relay)
        } else if *method == Method::POST || path.starts_with("/v1/transactions/") {
            Some(Self::Write)
        } else {
            path.starts_with("/v1/").then_some(Self::Read)
        }
    }
}

type Counted = (IpAddr, Kind);

/// How many of each since its window began.
#[derive(Default, Clone)]
struct Counts(Arc<Mutex<HashMap<Counted, (Instant, u32)>>>);

impl Counts {
    /// Counts one more, and says how many seconds to wait if that is over `most`.
    fn over(&self, who: Counted, most: u32) -> Option<u64> {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() > REMEMBERED {
            map.retain(|_, (since, _)| since.elapsed() < WINDOW);
        }
        let (since, count) = map.entry(who).or_insert((Instant::now(), 0));
        if since.elapsed() >= WINDOW {
            (*since, *count) = (Instant::now(), 0);
        }
        *count = count.saturating_add(1);
        (*count > most).then(|| (WINDOW.saturating_sub(since.elapsed())).as_secs() + 1)
    }

    /// Takes one back.
    fn forgive(&self, who: Counted) {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, count)) = map.get_mut(&who) {
            *count = count.saturating_sub(1);
        }
    }
}

#[derive(Clone)]
struct Guard {
    counts: Counts,
    reads: u32,
    writes: u32,
    trust_proxy: bool,
    csp: HeaderValue,
}

impl Guard {
    /// Counts a request, and says how many seconds to wait if it is one too many.
    fn over(&self, who: IpAddr, kind: Kind) -> Option<u64> {
        let most = match kind {
            Kind::Read => self.reads,
            Kind::Write => self.writes,
            Kind::Relay => RELAY_WRITES_PER_MINUTE,
            Kind::WrongSignature => WRONG_SIGNATURES_PER_MINUTE,
        };
        self.counts.over((who, kind), most)
    }

    /// Whose limits a request counts against. One customer of a provider has a whole /64 of version 6 addresses.
    fn caller(&self, request: &Request) -> IpAddr {
        // The last entry is the one our own proxy added. Earlier ones are the caller's to invent.
        let forwarded = request
            .headers()
            .get("x-forwarded-for")
            .filter(|_| self.trust_proxy)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok());
        let address = forwarded.unwrap_or_else(|| {
            request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map_or(IpAddr::from([0, 0, 0, 0]), |c| c.0.ip())
        });
        match address.to_canonical() {
            IpAddr::V6(v6) => (v6.to_bits() >> 64 << 64).to_be_bytes().into(),
            v4 => v4,
        }
    }
}

async fn guard(State(guard): State<Guard>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let public = path.starts_with("/v1/");
    let api = public || path.starts_with("/relay/") || path == "/healthz" || path == "/readyz";
    let id = format!("req_{}", uuid::Uuid::now_v7().simple());
    let mut response = REQUEST_ID
        .scope(id.clone(), async {
            if public && request.method() == Method::OPTIONS {
                return StatusCode::NO_CONTENT.into_response();
            }
            let who = guard.caller(&request);
            let kind = Kind::of(request.method(), &path);
            let relay = kind == Some(Kind::Relay);
            // A signature counts as wrong until it proves right, so that many sent at once do not all pass.
            let wait = kind.and_then(|k| guard.over(who, k)).or_else(|| {
                let wait = relay.then(|| guard.over(who, Kind::WrongSignature))?;
                // One that is turned away was never looked at.
                if wait.is_some() {
                    guard.counts.forgive((who, Kind::WrongSignature));
                }
                wait
            });
            if let Some(wait) = wait {
                let problem = Problem::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "Too many requests.",
                );
                return Problem {
                    retry_after: Some(wait),
                    ..problem
                }
                .into_response();
            }
            let response = next.run(request).await;
            if relay && response.status() != StatusCode::FORBIDDEN {
                guard.counts.forgive((who, Kind::WrongSignature));
            }
            response
        })
        .await;
    let headers = response.headers_mut();
    let mut set = |name: &'static str, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            headers.insert(HeaderName::from_static(name), value);
        }
    };
    set("request-id", &id);
    set("x-content-type-options", "nosniff");
    set("referrer-policy", "no-referrer");
    set("x-frame-options", "DENY");
    set("strict-transport-security", "max-age=31536000");
    if public {
        set("access-control-allow-origin", "*");
        set("access-control-allow-methods", "GET, POST, OPTIONS");
        set(
            "access-control-allow-headers",
            "content-type, idempotency-key",
        );
        set(
            "access-control-expose-headers",
            "location, request-id, retry-after, idempotent-replayed",
        );
    }
    let cache = if api {
        "no-store"
    } else if path.starts_with("/_astro/") && response.status().is_success() {
        // These names carry a hash of their content.
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::CONTENT_SECURITY_POLICY, guard.csp);
    response
}

async fn ready(State(app): State<App>) -> Response {
    match sqlx::query("SELECT 1").execute(&app.db).await {
        Ok(_) => "ready".into_response(),
        Err(error) => {
            tracing::warn!(%error, "not ready");
            (StatusCode::SERVICE_UNAVAILABLE, "database unreachable").into_response()
        }
    }
}

pub fn wrap(routes: Router<App>, app: App) -> Router {
    // No inline scripts or styles and no wasm, like the mock server the website is tested against.
    let csp = format!(
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; \
         connect-src {CONNECT} {}; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        app.config.connect_sources
    );
    let guard_state = Guard {
        counts: Counts::default(),
        reads: app.config.reads_per_minute,
        writes: app.config.writes_per_minute,
        trust_proxy: app.config.trust_proxy,
        csp: HeaderValue::from_str(&csp).unwrap_or(HeaderValue::from_static("default-src 'self'")),
    };
    let mut router = routes
        .route("/healthz", get(async || "ok"))
        .route("/readyz", get(ready));
    let unknown = async || Problem::new(StatusCode::NOT_FOUND, "not_found", "No such resource.");
    router = router.route("/v1/{*rest}", axum::routing::any(unknown));
    router = match &app.config.web_dir {
        Some(dir) => router.fallback_service(
            ServeDir::new(dir).not_found_service(ServeFile::new(dir.join("404.html"))),
        ),
        None => router.fallback(unknown),
    };
    router
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn_with_state(guard_state, guard))
        .with_state(app)
}
