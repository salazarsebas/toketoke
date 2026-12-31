//! Public servers limit how much one address may ask. A guardian waits and asks again.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread::JoinHandle,
    time::Instant,
};

use toketoke_chains::{
    btc::{Chain, Source},
    stellar::rpc::{Error, Http, Rpc},
};

/// Gives `answers` in this order, one per connection.
fn server(answers: Vec<(&'static str, &'static str)>) -> (String, JoinHandle<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let mut count = 0;
        for (head, body) in answers {
            let (mut stream, _) = listener.accept().unwrap();
            // The requests here are one line each, far smaller than one packet.
            let read = stream.read(&mut [0; 4096]).unwrap();
            assert!(read > 0);
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {head}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{body}"
            )
            .unwrap();
            count += 1;
        }
        count
    });
    (url, served)
}

const BUSY: (&str, &str) = ("429 Too Many Requests\r\nretry-after: 0", "slow down");
const LATER: (&str, &str) = ("429 Too Many Requests\r\nretry-after: 1", "slow down");
const PASSPHRASE: (&str, &str) = (
    "200 OK",
    r#"{"jsonrpc":"2.0","id":1,"result":{"passphrase":"Test SDF Network ; September 2015"}}"#,
);

#[tokio::test]
async fn a_busy_stellar_server_is_asked_again() {
    let (url, served) = server(vec![BUSY, BUSY, PASSPHRASE]);
    let passphrase = Rpc::new(Http::new(url)).passphrase().await.unwrap();
    assert_eq!(passphrase, "Test SDF Network ; September 2015");
    assert_eq!(served.join().unwrap(), 3);
}

#[tokio::test]
async fn it_waits_as_long_as_the_server_asks_for() {
    let (url, _served) = server(vec![LATER, PASSPHRASE]);
    let start = Instant::now();
    Rpc::new(Http::new(url)).passphrase().await.unwrap();
    assert!(start.elapsed().as_millis() >= 1000);
}

/// Another failure can mean that the server did what we asked. That is for the caller to find out.
#[tokio::test]
async fn any_other_failure_is_reported_at_once() {
    let (url, served) = server(vec![("502 Bad Gateway", "")]);
    let error = Rpc::new(Http::new(url)).passphrase().await.unwrap_err();
    assert!(matches!(error, Error::Unanswered { .. }), "{error}");
    assert_eq!(served.join().unwrap(), 1);
}

#[tokio::test]
async fn a_busy_bitcoin_server_is_asked_again() {
    let hash = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";
    let (url, _served) = server(vec![LATER, ("200 OK", hash)]);
    let start = Instant::now();
    let found = Source::from_url(&url).block_hash(0).await.unwrap();
    assert_eq!(found.to_string(), hash);
    assert!(start.elapsed().as_millis() >= 1000);
}

#[tokio::test]
async fn a_lost_connection_says_why_but_not_where() {
    // Nothing listens there.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = format!("http://127.0.0.1:{port}/a-key-of-the-provider");
    let error = Rpc::new(Http::new(url)).passphrase().await.unwrap_err();
    let text = error.to_string().to_lowercase();
    assert!(text.contains("connection refused"), "{text}");
    assert!(!text.contains("a-key-of-the-provider"), "{text}");
}
