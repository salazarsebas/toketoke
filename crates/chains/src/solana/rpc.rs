//! The JSON-RPC of a Solana node.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{Key, key32};
use crate::{
    patience, reason,
    vault::{Error, Result},
};

const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Rpc {
    client: reqwest::Client,
    url: String,
}

pub struct Account {
    pub owner: Key,
    pub lamports: u64,
    pub data: Vec<u8>,
    pub executable: bool,
}

impl Rpc {
    pub fn new(url: &str) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| Error::Unreachable(reason(e)))?;
        Ok(Self {
            client,
            url: url.to_owned(),
        })
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let failed = |e| Error::Unreachable(reason(e));
        let response = patience::send(|| self.client.post(&self.url).json(&body)).await;
        let response = response
            .and_then(reqwest::Response::error_for_status)
            .map_err(failed)?;
        let mut answer: Value = response.json().await.map_err(failed)?;
        if let Some(message) = answer["error"]["message"].as_str() {
            return Err(Error::Unreachable(format!("{method}: {message}")));
        }
        answer
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(|| Error::Unreachable(format!("{method}: no result")))
    }

    pub async fn account(&self, key: &Key, commitment: &str) -> Result<Option<Account>> {
        Ok(self.accounts(&[*key], commitment).await?.pop().flatten())
    }

    /// At most 100 accounts, in the order of `keys`.
    pub async fn accounts(&self, keys: &[Key], commitment: &str) -> Result<Vec<Option<Account>>> {
        let names: Vec<_> = keys.iter().map(|k| bs58::encode(k).into_string()).collect();
        let params = json!([names, { "encoding": "base64", "commitment": commitment }]);
        let answer = self.call("getMultipleAccounts", params).await?;
        let list = answer["value"]
            .as_array()
            .filter(|list| list.len() == keys.len())
            .ok_or_else(nonsense)?;
        list.iter()
            .map(|entry| (!entry.is_null()).then(|| account(entry)).transpose())
            .collect()
    }
}

fn account(entry: &Value) -> Result<Account> {
    let data = entry["data"][0].as_str().ok_or_else(nonsense)?;
    Ok(Account {
        owner: key32(entry["owner"].as_str().ok_or_else(nonsense)?)?,
        lamports: number(&entry["lamports"])?,
        data: STANDARD.decode(data).map_err(|_| nonsense())?,
        executable: entry["executable"].as_bool().ok_or_else(nonsense)?,
    })
}

pub fn number(value: &Value) -> Result<u64> {
    value.as_u64().ok_or_else(nonsense)
}

fn nonsense() -> Error {
    Error::Unreachable("an answer that makes no sense".into())
}
