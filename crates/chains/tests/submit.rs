//! Looking an attempt up and building one, against a server made up in memory whose answers can be old.
#![allow(clippy::unwrap_used)]

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use serde_json::{Value, json};
use toketoke_chains::stellar::{
    Key, Network, Rpc, call_of,
    rpc::{Error as RpcError, Transport},
    rules::Attempt,
    submit::{self, Error, Fate},
    xdr::{
        AccountEntry, AccountEntryExt, LedgerEntryData, LedgerFootprint, Limits, ScVal,
        SequenceNumber, SorobanResources, SorobanTransactionData, SorobanTransactionDataExt,
        Thresholds, WriteXdr,
    },
};

const CONTRACT: &str = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";

/// Which ledger each answer names. The last one of a list is given from then on.
#[derive(Clone, Default)]
struct Server {
    entries: Arc<Mutex<VecDeque<u32>>>,
    simulations: Arc<Mutex<VecDeque<(u32, bool)>>>,
    asked: Arc<Mutex<Vec<&'static str>>>,
}

fn next<T: Copy>(list: &Mutex<VecDeque<T>>) -> T {
    let mut list = list.lock().unwrap();
    if list.len() > 1 {
        list.pop_front().unwrap()
    } else {
        list[0]
    }
}

fn account() -> LedgerEntryData {
    LedgerEntryData::Account(AccountEntry {
        account_id: source().account().clone(),
        balance: 1_000_000_000,
        seq_num: SequenceNumber(7),
        num_sub_entries: 0,
        inflation_dest: None,
        flags: 0,
        home_domain: Default::default(),
        thresholds: Thresholds([1, 0, 0, 0]),
        signers: Default::default(),
        ext: AccountEntryExt::V0,
    })
}

fn data() -> SorobanTransactionData {
    SorobanTransactionData {
        ext: SorobanTransactionDataExt::V0,
        resources: SorobanResources {
            footprint: LedgerFootprint {
                read_only: Default::default(),
                read_write: Default::default(),
            },
            instructions: 1,
            disk_read_bytes: 0,
            write_bytes: 0,
        },
        resource_fee: 100,
    }
}

impl Transport for Server {
    async fn call(&self, method: &'static str, params: Value) -> Result<Value, RpcError> {
        self.asked.lock().unwrap().push(method);
        let window = json!({
            "status": "healthy", "latestLedger": 90, "latestLedgerCloseTime": "1010",
            "oldestLedger": 1, "oldestLedgerCloseTime": "1",
        });
        Ok(match method {
            "getHealth" => window,
            "getTransaction" => {
                let mut answer = window;
                answer["status"] = json!("NOT_FOUND");
                answer
            }
            "getLedgerEntries" => json!({
                "latestLedger": next(&self.entries),
                "entries": [{ "key": params["keys"][0],
                              "xdr": account().to_xdr_base64(Limits::none()).unwrap() }],
            }),
            "simulateTransaction" => match next(&self.simulations) {
                (ledger, true) => json!({
                    "latestLedger": ledger,
                    "transactionData": data().to_xdr_base64(Limits::none()).unwrap(),
                    "results": [{ "xdr": ScVal::Void.to_xdr_base64(Limits::none()).unwrap() }],
                }),
                (ledger, false) => json!({ "latestLedger": ledger, "error": "already done" }),
            },
            other => panic!("not expected: {other}"),
        })
    }
}

fn source() -> Key {
    Key::from_seed(&[1; 32])
}

fn server(entries: &[u32], simulations: &[(u32, bool)]) -> (Server, Rpc<Server>) {
    let server = Server::default();
    server.entries.lock().unwrap().extend(entries);
    server.simulations.lock().unwrap().extend(simulations);
    (server.clone(), Rpc::new(server))
}

fn asked(server: &Server, method: &str) -> usize {
    let asked = server.asked.lock().unwrap();
    asked.iter().filter(|m| **m == method).count()
}

async fn prepare(rpc: &Rpc<Server>) -> Result<Attempt, Error> {
    let call = call_of(CONTRACT, "f", vec![]).unwrap();
    let network = Network::new("made up");
    submit::prepare(rpc, network, &source(), &[], &call, 100).await
}

#[tokio::test]
async fn a_look_sends_nothing() {
    let (server, rpc) = server(&[90], &[]);
    let attempt = Attempt {
        hash: [7; 32],
        account: source().address(),
        sequence: 8,
        xdr: vec![1],
        built_at: 1000,
        valid_until: 1045,
    };
    assert_eq!(submit::look(&rpc, &attempt).await.unwrap(), Fate::Open);
    assert_eq!(*server.asked.lock().unwrap(), ["getTransaction"]);
}

#[tokio::test]
async fn an_answer_from_before_the_ledger_is_asked_again() {
    let (server, rpc) = server(&[99, 100], &[(99, true), (100, true)]);
    let attempt = prepare(&rpc).await.unwrap();
    assert_eq!(attempt.sequence, 8);
    assert_eq!(asked(&server, "getLedgerEntries"), 2);
    assert_eq!(asked(&server, "simulateTransaction"), 2);

    // An old refusal says as little as an old success.
    let (server, rpc) = self::server(&[100], &[(99, false), (100, true)]);
    prepare(&rpc).await.unwrap();
    assert_eq!(asked(&server, "simulateTransaction"), 2);
    let (_, rpc) = self::server(&[100], &[(100, false)]);
    assert!(matches!(prepare(&rpc).await, Err(Error::Refused(_))));
}

#[tokio::test]
async fn a_server_that_stays_behind_is_an_error() {
    let (server, rpc) = server(&[100], &[(99, true)]);
    let error = prepare(&rpc).await.unwrap_err();
    assert!(
        matches!(error, Error::Rpc(RpcError::Unanswered { .. })),
        "{error}"
    );
    assert_eq!(asked(&server, "simulateTransaction"), 10);
}
