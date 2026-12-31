//! The program itself, from its start until it guards.
#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

const TESTNET: &str = "Test SDF Network ; September 2015";
const SIGNET: &str = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";

/// Starts two co-signers whose four sources are one server. It hangs up on the first caller.
fn start(name: &str, passphrase: &'static str) -> Child {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let (mut stream, mut request) = (stream.unwrap(), [0; 4096]);
            let read = stream.read(&mut request).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let network = format!(r#"{{"id":1,"result":{{"passphrase":"{passphrase}"}}}}"#);
            let body = match request[..read].starts_with(b"POST") {
                true => &network,
                false => SIGNET,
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
        "bridge": "CDSCOTGXMMA2ZPH7NAHWMS73LJEEREI4JB5RP4M2I27ZWQXBD4RS6ZNT",
        "vaults": [format!("0020{}", "11".repeat(32))],
        "stellar_rpc": urls,
        "bitcoin": urls,
        "state_dir": dir,
    });
    std::fs::write(&config, settings.to_string()).unwrap();
    // As the deployment tool wrote these files before there were vaults on other networks, and as it does now.
    let identities = [
        serde_json::json!({ "role": "cosigner", "bitcoin_key": "01".repeat(32) }),
        serde_json::json!({
            "role": "cosigner",
            "bitcoin_key": "02".repeat(32),
            "attestation_key": "03".repeat(32),
            "message_key": "04".repeat(32),
        }),
    ];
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
    let mut guardian = start("waits", TESTNET);
    let mut line = String::new();
    let mut output = BufReader::new(guardian.stdout.take().unwrap());
    output.read_line(&mut line).unwrap();
    guardian.kill().unwrap();
    guardian.wait().unwrap();
    assert!(line.ends_with("with 2 keys\n"), "{line:?}");
}

#[test]
fn it_ends_if_a_server_is_on_another_network() {
    let guardian = start("ends", "Public Global Stellar Network ; September 2015");
    let output = guardian.wait_with_output().unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(said.contains("network \"Public Global"), "{said}");
}
