//! The program itself, from its start until it guards.
#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const TESTNET: &str = "Test SDF Network ; September 2015";
const SIGNET: &str = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";
const CONTRACT: &str = "CDSCOTGXMMA2ZPH7NAHWMS73LJEEREI4JB5RP4M2I27ZWQXBD4RS6ZNT";

/// Starts two co-signers whose four sources are one server. It hangs up on the first caller. With a vault on another
/// network, what it says there is to do is a deposit of that vault, and from the second time on also a payout.
fn start(name: &str, passphrase: &'static str, vault: Option<[String; 2]>) -> Child {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut orders = "";
        for (n, stream) in listener.incoming().enumerate() {
            let (mut stream, mut request) = (stream.unwrap(), [0; 4096]);
            let read = stream.read(&mut request).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let network = format!(r#"{{"id":1,"result":{{"passphrase":"{passphrase}"}}}}"#);
            let body = match &request[..read] {
                post if post.starts_with(b"POST") => network,
                get if get.starts_with(b"GET /relay/") => {
                    let id = "11".repeat(32);
                    let credit = format!(
                        r#"{{"asset":"tkETH","gateway":"{CONTRACT}","id":"{id}","tx":"","terms":{{"to":"","salt":0,"refund":"{id}"}}}}"#
                    );
                    let work = format!(r#"{{"credits":[{credit}],"orders":[{orders}]}}"#);
                    orders = r#""a payout""#;
                    work
                }
                _ => SIGNET.into(),
            };
            let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length";
            write!(stream, "{head}: {}\r\n\r\n{body}", body.len()).ok();
        }
    });

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("guardian.json");
    let urls = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    let settings = serde_json::json!({
        "server": urls[0],
        "bridge": CONTRACT,
        "vaults": [format!("0020{}", "11".repeat(32))],
        "stellar_rpc": urls,
        "bitcoin": urls,
        "state_dir": dir,
        "routes": vault.iter().map(|rpc| serde_json::json!({
            "kind": "ethereum",
            "gateway": CONTRACT,
            "network": "00".repeat(32),
            "vault": "00".repeat(32),
            "coin": "",
            "start": 0,
            "rpc": rpc,
        })).collect::<Vec<_>>(),
    });
    std::fs::write(&config, settings.to_string()).unwrap();
    let complete = |n: &str| {
        serde_json::json!({
            "role": "cosigner",
            "bitcoin_key": n.repeat(32),
            "attestation_key": "03".repeat(32),
            "message_key": "04".repeat(32),
        })
    };
    // As the deployment tool wrote these files before there were vaults on other networks, and as it does now.
    let first = match vault {
        None => serde_json::json!({ "role": "cosigner", "bitcoin_key": "01".repeat(32) }),
        Some(_) => complete("01"),
    };
    let identities = [first, complete("02")];
    let mut command = Command::new(env!("CARGO_BIN_EXE_toketoke-guardian"));
    command.arg("--config").arg(config);
    for (n, keys) in identities.iter().enumerate() {
        let path = dir.join(format!("cosigner-{n}.json"));
        std::fs::write(&path, keys.to_string()).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        command.arg("--identity").arg(path);
    }
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn it_waits_for_a_server_that_does_not_answer_yet() {
    let mut guardian = start("waits", TESTNET, None);
    let mut line = String::new();
    let mut output = BufReader::new(guardian.stdout.take().unwrap());
    output.read_line(&mut line).unwrap();
    guardian.kill().unwrap();
    guardian.wait().unwrap();
    assert!(line.ends_with("with 2 keys\n"), "{line:?}");
}

#[test]
fn it_ends_if_a_server_is_on_another_network() {
    let guardian = start(
        "ends",
        "Public Global Stellar Network ; September 2015",
        None,
    );
    let output = guardian.wait_with_output().unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(said.contains("network \"Public Global"), "{said}");
}

#[test]
fn a_network_that_hangs_does_not_hold_up_the_others() {
    // Connections are taken by the system, and nobody ever reads from them.
    let hangs = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").unwrap());
    let urls = hangs
        .each_ref()
        .map(|l| format!("http://{}", l.local_addr().unwrap()));
    let mut guardian = start("hangs", TESTNET, Some(urls));
    let output = BufReader::new(guardian.stdout.take().unwrap());
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        for line in output.lines() {
            tell.send(line.unwrap()).ok();
        }
    });
    let mut lines = Vec::new();
    while let Ok(line) = told.recv_timeout(Duration::from_secs(10)) {
        let done = line.starts_with("payout a payout: refused");
        lines.push(line);
        if done {
            break;
        }
    }
    guardian.kill().unwrap();
    guardian.wait().unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
}
