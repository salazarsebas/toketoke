//! JSON-RPC over HTTP, with the answers that the client reads.

use std::time::Duration;

use serde_json::{Value, json};
use toketoke_attestation::Word;

use super::codec::keccak;
use crate::{patience, vault::Error, vault::Result};

const TIMEOUT: Duration = Duration::from_secs(30);

/// What the vault can say when it refuses a call.
const ERRORS: [&str; 8] = [
    "BelowMinimum()",
    "WrongGuardians()",
    "WrongQuorum()",
    "BadSignature()",
    "AlreadyPaid()",
    "BadRecipient()",
    "OverLimit()",
    "PaymentFailed()",
];

pub struct Rpc {
    client: reqwest::Client,
    url: String,
}

impl Rpc {
    pub fn new(url: &str) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| Error::Unreachable(crate::reason(e)))?;
        Ok(Rpc {
            client,
            url: url.to_owned(),
        })
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let request = json!({ "jsonrpc": "2.0", "id": 0, "method": method, "params": params });
        answer(method, self.post(&request).await?)
    }

    /// Several calls in one request. The answers are in the order of the calls.
    pub async fn batch(&self, method: &str, params: Vec<Value>) -> Result<Vec<Value>> {
        let count = params.len();
        let requests: Vec<_> = params
            .into_iter()
            .enumerate()
            .map(|(id, params)| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .collect();
        let Value::Array(mut replies) = self.post(&Value::Array(requests)).await? else {
            return Err(odd(method));
        };
        replies.sort_by_key(|r| r["id"].as_u64());
        if replies.len() != count {
            return Err(odd(method));
        }
        replies.into_iter().map(|r| answer(method, r)).collect()
    }

    async fn post(&self, body: &Value) -> Result<Value> {
        let lost = |e| Error::Unreachable(crate::reason(e));
        let mut tries = 0;
        let response = loop {
            let request = self.client.post(&self.url).json(body);
            let response = request.send().await.map_err(lost)?;
            if !patience::is_busy(&response) || tries == patience::RETRIES {
                break response;
            }
            tokio::time::sleep(patience::wait(tries, Some(&response))).await;
            tries += 1;
        };
        let response = response.error_for_status().map_err(lost)?;
        response.json().await.map_err(lost)
    }
}

/// The result of one reply. Only a call that the contract turned down counts as `Refused`, anything else may pass.
fn answer(method: &str, mut reply: Value) -> Result<Value> {
    let Some(error) = reply.get("error").filter(|e| !e.is_null()) else {
        return match reply.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(odd(method)),
        };
    };
    let message = error["message"].as_str().unwrap_or("no message");
    if error["code"] != 3 && !message.contains("revert") {
        return Err(Error::Unreachable(format!("{method}: {message}")));
    }
    let data = error["data"].as_str().unwrap_or_default();
    let name = ERRORS.iter().find(|name| {
        data.starts_with(&format!("0x{}", hex::encode(&keccak(name.as_bytes())[..4])))
    });
    Err(Error::Refused(match name {
        Some(name) => format!("{message}: {name}"),
        None => message.to_owned(),
    }))
}

pub fn odd(what: &str) -> Error {
    Error::Unreachable(format!("{what}: an answer that makes no sense"))
}

/// A number, written as `0x1a`.
pub fn quantity(value: &Value) -> Result<u128> {
    let digits = value.as_str().and_then(|s| s.strip_prefix("0x"));
    digits
        .and_then(|d| u128::from_str_radix(d, 16).ok())
        .ok_or_else(|| odd("number"))
}

pub fn small(value: &Value) -> Result<u64> {
    u64::try_from(quantity(value)?).map_err(|_| odd("number"))
}

pub fn bytes(value: &Value) -> Result<Vec<u8>> {
    let digits = value.as_str().and_then(|s| s.strip_prefix("0x"));
    digits
        .and_then(|d| hex::decode(d).ok())
        .ok_or_else(|| odd("bytes"))
}

pub fn word(value: &Value) -> Result<Word> {
    bytes(value)?.try_into().map_err(|_| odd("word"))
}

pub fn hex_of(bytes: &[u8]) -> String {
    format!("0x{}", hex::encode(bytes))
}
