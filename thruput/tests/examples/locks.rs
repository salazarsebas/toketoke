//! Prints a ledger of our own Stellar with two locks in it, as hex in JSON. `builder/test/node.ts` takes it to a real node.
//!
//! `cargo run --example locks RECIPIENT`, the recipient as 64 hex digits.

use toketoke_thruput_tests::stellar::{
    self, Decision, ESCROW, decide, header, lock, outcome, results, succeeded,
};
use toketoke_thruput_tests::{XLM, client_settings};

const TRANSACTION: [u8; 32] = [0x77; 32];
const SEQUENCE: u32 = 1000;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn main() {
    let text = std::env::args().nth(1).expect("the recipient");
    let recipient: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex"))
        .collect();
    let recipient = recipient.try_into().expect("32 bytes");
    let outcome = outcome(&[
        lock(ESCROW, [1; 32], recipient, 5 * XLM),
        lock(ESCROW, [2; 32], recipient, 7 * XLM),
    ]);
    let results = results(&[
        succeeded([1; 32], b"another"),
        succeeded(TRANSACTION, &outcome),
        succeeded([2; 32], b"third"),
    ]);
    let Decision {
        header,
        statements,
        set,
        ..
    } = decide(SEQUENCE, header(SEQUENCE, [6; 32], &results));
    let settings = client_settings();
    let list = |all: Vec<String>| format!("[\"{}\"]", all.join("\",\""));
    println!(
        r#"{{"sequence":{SEQUENCE},"network":"{}","quorum":{},"validators":{},"escrow":"{}","header":"{}","statements":{},"set":"{}","transaction":"{}","results":"{}","outcome":"{}"}}"#,
        hex(&stellar::network()),
        settings.quorum,
        list(settings.validators.iter().map(|key| hex(key)).collect()),
        hex(&ESCROW),
        hex(&header),
        list(statements.iter().map(|statement| hex(statement)).collect()),
        hex(&set),
        hex(&TRANSACTION),
        hex(&results),
        hex(&outcome),
    );
}
