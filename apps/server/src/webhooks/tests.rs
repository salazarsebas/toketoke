//! Every way in which an address from a stranger is refused. The receivers here are on this machine, which the real
//! sender never reaches, so most tests let it reach exactly that.

use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::routing::post;

use super::*;

type Found = Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send + 'static>>;

fn answer(addresses: &'static [&'static str]) -> Found {
    Box::pin(async move { Ok(addresses.iter().map(|a| a.parse().expect("ip")).collect()) })
}

fn here(_: String) -> Found {
    answer(&["127.0.0.1"])
}

fn loopback(address: IpAddr) -> bool {
    address.is_loopback()
}

fn any(url: &str) -> Result<Url, &'static str> {
    Url::parse(url).map_err(|_| "no URL")
}

fn headers() -> [(&'static str, String); 3] {
    [
        ("webhook-id", "a".into()),
        ("webhook-timestamp", "1".into()),
        ("webhook-signature", "v1,x".into()),
    ]
}

/// A sender that may reach this machine, over plain HTTP.
fn near(lookup: Lookup) -> Sender {
    Sender::with(lookup, loopback, any, false, Duration::from_millis(500)).expect("a client")
}

async fn serve_here(router: Router) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let port = listener.local_addr().expect("an address").port();
    tokio::spawn(async move { axum::serve(listener, router).await });
    port
}

#[test]
fn only_public_addresses() {
    for refused in [
        "0.0.0.0",
        "10.1.2.3",
        "100.64.0.1",
        "127.0.0.1",
        "127.255.255.254",
        "169.254.169.254",
        "168.63.129.16",
        "172.16.0.1",
        "172.31.255.255",
        "192.0.0.192",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.1.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::127.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:8.8.8.8",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b:1::1",
        "100::1",
        "2001::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "3fff::1",
        "fc00::1",
        "fd00:ec2::254",
        "fe80::1",
        "fec0::1",
        "ff02::1",
    ] {
        assert!(!is_public(refused.parse().expect("ip")), "{refused}");
    }
    for public in [
        "1.1.1.1",
        "8.8.8.8",
        "100.128.0.1",
        "172.32.0.1",
        "192.169.0.1",
        "2606:4700:4700::1111",
        "2a00:1450:4001::200e",
        "2001:4860:4860::8888",
    ] {
        assert!(is_public(public.parse().expect("ip")), "{public}");
    }
}

#[test]
fn only_https_on_port_443() {
    for refused in [
        "http://example.com/x",
        "ftp://example.com/x",
        "file:///etc/passwd",
        "https://example.com:8443/x",
        "https://example.com:80/x",
        "https://user@example.com/x",
        "https://user:word@example.com/x",
        "https://127.0.0.1/x",
        "https://2130706433/x",
        "https://0x7f.1/x",
        "https://[::1]/x",
        "https://[::ffff:169.254.169.254]/x",
        "https://[fd00:ec2::254]/x",
        "https://169.254.169.254/latest/meta-data",
        "example.com",
        "",
    ] {
        assert!(Hook::new(refused).is_err(), "{refused}");
    }
    assert!(Hook::new(&format!("https://example.com/{}", "a".repeat(2048))).is_err());
    for good in [
        "https://example.com/hooks?token=1",
        "https://example.com:443/",
        "https://[2606:4700:4700::1111]/x",
    ] {
        assert!(Hook::new(good).is_ok(), "{good}");
    }
}

#[tokio::test]
async fn a_name_that_points_inside_is_not_called() {
    // The real rules, with a name server that lies.
    for lookup in [
        (|_| answer(&["127.0.0.1"])) as Lookup,
        |_| answer(&["10.0.0.1"]),
        |_| answer(&["169.254.169.254"]),
        |_| answer(&["::1"]),
        |_| answer(&["fd12:3456::1"]),
        |_| answer(&["fe80::1"]),
        |_| answer(&["::ffff:192.168.0.1"]),
        // One good address does not make up for the other.
        |_| answer(&["1.1.1.1", "127.0.0.1"]),
        |_| answer(&[]),
    ] {
        let sender = Sender::with(lookup, is_public, checked, true, TIMEOUT).expect("a client");
        let refused = sender
            .post("https://hooks.example.com/", headers(), Vec::new())
            .await
            .expect_err("refused");
        assert!(refused.contains("address refused"), "{refused}");
    }
    let real = Sender::new().expect("a client");
    for url in ["https://127.0.0.1/", "https://[::1]/", "https://localhost/"] {
        let refused = real.post(url, headers(), Vec::new()).await;
        assert!(refused.expect_err(url).contains("public") || url.contains("localhost"));
    }
    assert!(
        real.post("http://example.com/", headers(), Vec::new())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn it_connects_to_the_address_that_was_checked() {
    static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
    fn once(_: String) -> Found {
        // A name that changes its answer after the check must not get a second question.
        if LOOKUPS.fetch_add(1, Ordering::SeqCst) == 0 {
            answer(&["127.0.0.1"])
        } else {
            answer(&["10.0.0.1"])
        }
    }
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let port = serve_here(Router::new().route(
        "/",
        post(async || {
            CALLS.fetch_add(1, Ordering::SeqCst);
        }),
    ))
    .await;
    let url = format!("http://no-such-name.invalid:{port}/");
    near(once)
        .post(&url, headers(), Vec::new())
        .await
        .expect("delivered");
    assert_eq!(LOOKUPS.load(Ordering::SeqCst), 1);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
}

/// A proxy would look the name up and connect for us, past every check. The environment is only read by a new
/// process, so the test runs itself again with one that names a proxy.
#[tokio::test]
async fn a_proxy_of_the_environment_is_not_used() {
    if std::env::var_os("HTTP_PROXY").is_some() {
        let port = serve_here(Router::new().route("/", post(async || {}))).await;
        let url = format!("http://name.invalid:{port}/");
        near(here)
            .post(&url, headers(), Vec::new())
            .await
            .expect("delivered directly");
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().expect("this test"))
        .args([
            "webhooks::tests::a_proxy_of_the_environment_is_not_used",
            "--exact",
        ])
        // Nobody listens there, so a request that went to it would fail.
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output();
    let output = output.expect("it runs");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{said}"
    );
}

#[tokio::test]
async fn a_redirect_is_not_followed() {
    static FOLLOWED: AtomicUsize = AtomicUsize::new(0);
    let router = Router::new()
        .route(
            "/",
            post(async || {
                (
                    StatusCode::TEMPORARY_REDIRECT,
                    [(header::LOCATION, "/inside")],
                )
            }),
        )
        .route(
            "/inside",
            post(async || {
                FOLLOWED.fetch_add(1, Ordering::SeqCst);
            }),
        );
    let port = serve_here(router).await;
    let url = format!("http://name.invalid:{port}/");
    let result = near(here).post(&url, headers(), Vec::new()).await;
    assert_eq!(result, Err("HTTP 307".into()));
    assert_eq!(FOLLOWED.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_slow_or_endless_answer_costs_little() {
    let endless = async || {
        let chunk = Ok::<_, std::io::Error>(vec![0u8; 4096]);
        Body::from_stream(futures_util::stream::repeat_with(move || {
            chunk
                .as_ref()
                .map(Clone::clone)
                .map_err(|e| e.kind().into()) as std::io::Result<Vec<u8>>
        }))
    };
    let silent = async || std::future::pending::<()>().await;
    let router = Router::new()
        .route("/endless", post(endless))
        .route("/silent", post(silent));
    let port = serve_here(router).await;
    let sender = near(here);
    let started = std::time::Instant::now();
    sender
        .post(
            &format!("http://name.invalid:{port}/endless"),
            headers(),
            Vec::new(),
        )
        .await
        .expect("the status is enough");
    let silent = sender
        .post(
            &format!("http://name.invalid:{port}/silent"),
            headers(),
            Vec::new(),
        )
        .await;
    assert!(silent.is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn signs_as_standard_webhooks_does() {
    // The example of the specification, so that their libraries check ours.
    let secret = STANDARD
        .decode("MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw")
        .expect("base64");
    assert_eq!(
        sign(
            &secret,
            "msg_p5jXN8AQM9LWM0D4loKWxJek",
            1_614_265_330,
            br#"{"test": 2432232314}"#
        ),
        "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE="
    );
}
