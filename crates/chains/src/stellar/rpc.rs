//! The calls a sender and a reader need, with every field kept that a decision depends on.
//!
//! `send` must tell PENDING, DUPLICATE and TRY_AGAIN_LATER apart, and a refusal from a lost connection. A lookup needs
//! the clock of the ledger, without which "not found" means nothing.

use std::{future::Future, time::Duration};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};
use stellar_xdr::{
    LedgerEntryData, LedgerKey, Limits, ReadXdr, ScVal, SorobanAuthorizationEntry,
    SorobanTransactionData, TransactionEnvelope, TransactionMeta, TransactionResult, WriteXdr,
};

use super::rules::{Found, Ledger, Sent, Window};
use crate::patience;

/// Replies come from a server we may not run. Real ones are a handful of levels deep.
const LIMITS: Limits = Limits {
    depth: 500,
    len: 32 << 20,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No answer, or none we can read. **The server may have done what we asked.**
    #[error("{method}: no usable answer: {reason}")]
    Unanswered {
        method: &'static str,
        reason: String,
    },
    /// The server read the request and declined it.
    #[error("{method}: declined with {code}: {message}")]
    Declined {
        method: &'static str,
        code: i32,
        message: String,
    },
}

/// Carries one JSON-RPC request.
pub trait Transport: Send + Sync {
    fn call(
        &self,
        method: &'static str,
        params: Value,
    ) -> impl Future<Output = Result<Value, Error>> + Send;
}

/// An HTTP client and an address.
#[derive(Clone, Debug)]
pub struct Http {
    client: reqwest::Client,
    url: String,
}

impl Http {
    pub fn new(url: impl Into<String>) -> Self {
        Http {
            client: reqwest::Client::new(),
            url: url.into(),
        }
    }
}

impl Transport for Http {
    async fn call(&self, method: &'static str, params: Value) -> Result<Value, Error> {
        let lost = |e: reqwest::Error| Error::Unanswered {
            method,
            reason: crate::reason(e),
        };
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let mut tries = 0;
        let response = loop {
            let request = self.client.post(&self.url).json(&body);
            let response = request.send().await.map_err(lost)?;
            if !patience::is_busy(&response) || tries == patience::RETRIES {
                break response;
            }
            tokio::time::sleep(patience::wait(tries, Some(&response))).await;
            tries += 1;
        };
        let mut reply: Value = response
            .error_for_status()
            .map_err(lost)?
            .json()
            .await
            .map_err(lost)?;
        if let Some(e) = reply.get("error").filter(|e| !e.is_null()) {
            let code = e["code"]
                .as_i64()
                .and_then(|c| i32::try_from(c).ok())
                .unwrap_or_default();
            return Err(Error::Declined {
                method,
                code,
                message: e["message"].as_str().unwrap_or_default().into(),
            });
        }
        match reply.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(Error::Unanswered {
                method,
                reason: "neither result nor error".into(),
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Rpc<T = Http> {
    transport: T,
    timeout: Duration,
}

/// Where a transaction stands, according to one server at one moment.
#[derive(Clone, Debug)]
pub struct Lookup {
    pub found: Found,
    pub window: Window,
    /// Set if it is in a ledger.
    pub detail: Option<Detail>,
}

#[derive(Clone, Debug)]
pub struct Detail {
    pub fee_charged: i64,
    pub fee_bump: bool,
    pub result: TransactionResult,
    /// What the contract returned.
    pub value: Option<ScVal>,
}

/// What a transaction would do and what it would need.
#[derive(Clone, Debug)]
pub struct Simulation {
    pub ledger: u32,
    pub data: SorobanTransactionData,
    pub auth: Vec<SorobanAuthorizationEntry>,
    pub value: ScVal,
}

#[derive(Clone, Debug)]
pub enum Simulated {
    Works(Box<Simulation>),
    /// The contract or the host refused. The text is for people: "already credited" and a bug can look the same.
    Refuses {
        ledger: u32,
        why: String,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Since<'a> {
    Ledger(u32),
    Cursor(&'a str),
}

#[derive(Clone, Debug)]
pub struct Events {
    pub latest_ledger: u32,
    pub cursor: Option<String>,
    pub events: Vec<Event>,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub ledger: u32,
    pub id: String,
    pub tx_hash: String,
    pub contract: String,
    pub topics: Vec<ScVal>,
    pub value: ScVal,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub data: LedgerEntryData,
    pub live_until: Option<u32>,
}

impl<T: Transport> Rpc<T> {
    pub fn new(transport: T) -> Self {
        Rpc {
            transport,
            timeout: Duration::from_secs(15),
        }
    }

    async fn ask<R: DeserializeOwned>(
        &self,
        method: &'static str,
        params: Value,
    ) -> Result<R, Error> {
        let unanswered = |reason: String| Error::Unanswered { method, reason };
        let reply = tokio::time::timeout(self.timeout, self.transport.call(method, params)).await;
        let reply = reply
            .map_err(|_| unanswered(format!("nothing within {} s", self.timeout.as_secs())))??;
        serde_json::from_value(reply).map_err(|e| unanswered(e.to_string()))
    }

    /// The ledgers this server covers. A short answer: `getLatestLedger` says the same with 390 KB of metadata.
    pub async fn window(&self) -> Result<Window, Error> {
        #[derive(Deserialize)]
        struct Health {
            status: String,
            #[serde(flatten)]
            window: RawWindow,
        }
        let health: Health = self.ask("getHealth", json!({})).await?;
        if health.status != "healthy" {
            return Err(Error::Unanswered {
                method: "getHealth",
                reason: health.status,
            });
        }
        Ok(health.window.into())
    }

    pub async fn passphrase(&self) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Network {
            passphrase: String,
        }
        Ok(self
            .ask::<Network>("getNetwork", json!({}))
            .await?
            .passphrase)
    }

    /// Looks a transaction up by its hash. The hash of the inner transaction also finds a fee bump of it.
    pub async fn transaction(&self, hash: &[u8; 32]) -> Result<Lookup, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            status: String,
            #[serde(flatten)]
            window: RawWindow,
            // 0 if it was not found, not absent.
            #[serde(default)]
            ledger: u32,
            #[serde(default)]
            fee_bump: bool,
            result_xdr: Option<String>,
            result_meta_xdr: Option<String>,
        }
        const METHOD: &str = "getTransaction";
        let raw: Raw = self
            .ask(METHOD, json!({ "hash": hex::encode(hash) }))
            .await?;
        let found = match raw.status.as_str() {
            "SUCCESS" => Found::Applied { ledger: raw.ledger },
            "FAILED" => Found::Failed { ledger: raw.ledger },
            "NOT_FOUND" => {
                return Ok(Lookup {
                    found: Found::NotFound,
                    window: raw.window.into(),
                    detail: None,
                });
            }
            other => {
                return Err(Error::Unanswered {
                    method: METHOD,
                    reason: format!("unknown status {other:?}"),
                });
            }
        };
        let result: TransactionResult = decode(METHOD, &raw.result_xdr.unwrap_or_default())?;
        let value = match raw
            .result_meta_xdr
            .map(|m| decode(METHOD, &m))
            .transpose()?
        {
            Some(TransactionMeta::V4(m)) => m.soroban_meta.and_then(|m| m.return_value),
            Some(TransactionMeta::V3(m)) => m.soroban_meta.map(|m| m.return_value),
            _ => None,
        };
        let detail = Detail {
            fee_charged: result.fee_charged,
            fee_bump: raw.fee_bump,
            result,
            value,
        };
        Ok(Lookup {
            found,
            window: raw.window.into(),
            detail: Some(detail),
        })
    }

    /// Hands signed bytes to one server.
    pub async fn send(&self, envelope: &[u8]) -> Result<Sent, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            status: String,
            error_result_xdr: Option<String>,
        }
        const METHOD: &str = "sendTransaction";
        let raw: Raw = self
            .ask(METHOD, json!({ "transaction": base64(envelope) }))
            .await?;
        match raw.status.as_str() {
            "PENDING" => Ok(Sent::Queued),
            "DUPLICATE" => Ok(Sent::Duplicate),
            "TRY_AGAIN_LATER" => Ok(Sent::Later),
            "ERROR" => {
                let result: TransactionResult =
                    decode(METHOD, &raw.error_result_xdr.unwrap_or_default())?;
                Ok(Sent::Refused {
                    code: result.result.discriminant(),
                    fee_wanted: result.fee_charged,
                })
            }
            other => Err(Error::Unanswered {
                method: METHOD,
                reason: format!("unknown status {other:?}"),
            }),
        }
    }

    /// Runs a call without sending it. With signed authorisations the server checks them, otherwise it records which
    /// ones are needed.
    pub async fn simulate(&self, envelope: &TransactionEnvelope) -> Result<Simulated, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            latest_ledger: u32,
            error: Option<String>,
            transaction_data: Option<String>,
            #[serde(default)]
            results: Vec<RawResult>,
            restore_preamble: Option<Value>,
        }
        #[derive(Deserialize)]
        struct RawResult {
            #[serde(default)]
            auth: Option<Vec<String>>,
            xdr: String,
        }
        const METHOD: &str = "simulateTransaction";
        let bytes = envelope.to_xdr(LIMITS).map_err(|e| Error::Unanswered {
            method: METHOD,
            reason: e.to_string(),
        })?;
        let raw: Raw = self
            .ask(METHOD, json!({ "transaction": base64(&bytes) }))
            .await?;
        // A failed simulation is a successful answer with an error inside.
        if let Some(error) = raw.error {
            return Ok(Simulated::Refuses {
                ledger: raw.latest_ledger,
                why: error,
            });
        }
        if raw.restore_preamble.is_some() {
            let why = "an entry it needs is archived and has to be restored first".into();
            return Ok(Simulated::Refuses {
                ledger: raw.latest_ledger,
                why,
            });
        }
        let incomplete = || Error::Unanswered {
            method: METHOD,
            reason: "no result in the answer".into(),
        };
        let result = raw.results.into_iter().next().ok_or_else(incomplete)?;
        let auth = result
            .auth
            .unwrap_or_default()
            .iter()
            .map(|a| decode(METHOD, a))
            .collect::<Result<_, _>>()?;
        Ok(Simulated::Works(Box::new(Simulation {
            ledger: raw.latest_ledger,
            data: decode(METHOD, &raw.transaction_data.ok_or_else(incomplete)?)?,
            auth,
            value: decode(METHOD, &result.xdr)?,
        })))
    }

    /// Reads entries from a server that has seen ledger `at_least`, in the order asked for. `None` if one is absent.
    ///
    /// Behind one address there are several servers, and the next answer can be older than the last one.
    pub async fn entries(
        &self,
        keys: &[LedgerKey],
        at_least: u32,
    ) -> Result<(u32, Vec<Option<Entry>>), Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            latest_ledger: u32,
            entries: Option<Vec<RawEntry>>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawEntry {
            key: String,
            xdr: String,
            live_until_ledger_seq: Option<u32>,
        }
        const METHOD: &str = "getLedgerEntries";
        let encoded = keys
            .iter()
            .map(|k| k.to_xdr_base64(LIMITS))
            .collect::<Result<Vec<_>, _>>();
        let encoded = encoded.map_err(|e| Error::Unanswered {
            method: METHOD,
            reason: e.to_string(),
        })?;
        for _ in 0..10 {
            let raw: Raw = self.ask(METHOD, json!({ "keys": encoded })).await?;
            if raw.latest_ledger < at_least {
                tokio::time::sleep(Duration::from_millis(700)).await;
                continue;
            }
            // Absent entries are left out of the answer, so the order says nothing.
            let mut found = Vec::with_capacity(keys.len());
            for key in &encoded {
                let entry = raw.entries.iter().flatten().find(|e| e.key == *key);
                let read = |e: &RawEntry| {
                    Ok(Entry {
                        data: decode(METHOD, &e.xdr)?,
                        live_until: e.live_until_ledger_seq,
                    })
                };
                found.push(entry.map(read).transpose()?);
            }
            return Ok((raw.latest_ledger, found));
        }
        Err(Error::Unanswered {
            method: METHOD,
            reason: format!("no server has seen ledger {at_least}"),
        })
    }

    /// Contract events of `contracts`, one page. Start with a ledger, go on with the cursor of the last page.
    pub async fn events(
        &self,
        contracts: &[String],
        since: Since<'_>,
        limit: u32,
    ) -> Result<Events, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            latest_ledger: u32,
            cursor: Option<String>,
            #[serde(default)]
            events: Vec<RawEvent>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawEvent {
            ledger: u32,
            id: String,
            tx_hash: String,
            contract_id: String,
            topic: Vec<String>,
            value: String,
            #[serde(default = "yes")]
            in_successful_contract_call: bool,
        }
        fn yes() -> bool {
            true
        }
        const METHOD: &str = "getEvents";
        let mut params = json!({
            "filters": [{ "type": "contract", "contractIds": contracts }],
            "pagination": { "limit": limit },
        });
        match since {
            Since::Ledger(ledger) => params["startLedger"] = json!(ledger),
            Since::Cursor(cursor) => params["pagination"]["cursor"] = json!(cursor),
        }
        let raw: Raw = self.ask(METHOD, params).await?;
        let mut events = Vec::with_capacity(raw.events.len());
        for e in raw.events {
            if !e.in_successful_contract_call {
                continue;
            }
            events.push(Event {
                ledger: e.ledger,
                id: e.id,
                tx_hash: e.tx_hash,
                contract: e.contract_id,
                topics: e
                    .topic
                    .iter()
                    .map(|t| decode(METHOD, t))
                    .collect::<Result<_, _>>()?,
                value: decode(METHOD, &e.value)?,
            });
        }
        Ok(Events {
            latest_ledger: raw.latest_ledger,
            cursor: raw.cursor,
            events,
        })
    }
}

/// The server sends sequence numbers as numbers and times as strings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawWindow {
    latest_ledger: u32,
    #[serde(deserialize_with = "seconds")]
    latest_ledger_close_time: u64,
    oldest_ledger: u32,
    #[serde(deserialize_with = "seconds")]
    oldest_ledger_close_time: u64,
}

impl From<RawWindow> for Window {
    fn from(w: RawWindow) -> Self {
        Window {
            oldest: Ledger {
                sequence: w.oldest_ledger,
                closed_at: w.oldest_ledger_close_time,
            },
            latest: Ledger {
                sequence: w.latest_ledger,
                closed_at: w.latest_ledger_close_time,
            },
        }
    }
}

fn seconds<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    match Value::deserialize(d)? {
        Value::String(s) => s.parse().map_err(serde::de::Error::custom),
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| serde::de::Error::custom("not a whole number")),
        _ => Err(serde::de::Error::custom("not a time")),
    }
}

fn decode<X: ReadXdr>(method: &'static str, text: &str) -> Result<X, Error> {
    X::from_xdr_base64(text, LIMITS).map_err(|e| Error::Unanswered {
        method,
        reason: format!("bad XDR: {e}"),
    })
}

fn base64(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::prelude::BASE64_STANDARD, bytes)
}
