//! JSON-RPC of a Starknet server, in forms that versions 0.8 to 0.10 all accept.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use starknet_crypto::Felt;

use crate::{
    patience,
    vault::{Error, Result},
};

/// The contract, or the transaction or what it ran, said no. Other codes are trouble of the server.
const REFUSALS: [i64; 8] = [20, 21, 40, 41, 52, 53, 54, 55];
/// `TXN_HASH_NOT_FOUND`.
const UNKNOWN_TRANSACTION: i64 = 29;
/// `INSUFFICIENT_RESOURCES_FOR_VALIDATE` and `FEE_BELOW_MINIMUM`: the network asks more than the transaction offers.
const TOO_CHEAP: [i64; 2] = [53, 65];
/// `INSUFFICIENT_ACCOUNT_BALANCE`, `VALIDATION_FAILURE` and `UNSUPPORTED_TX_VERSION`: no server takes these bytes.
const REJECTED: [i64; 3] = [54, 55, 61];
/// A server that does not answer must not hold up the others.
const CONNECT: Duration = Duration::from_secs(5);
const REQUEST: Duration = Duration::from_secs(20);

pub(super) struct Rpc {
    url: String,
    http: reqwest::Client,
}

#[derive(Deserialize)]
pub(super) struct Fault {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Value,
}

impl Fault {
    pub fn is_unknown_transaction(&self) -> bool {
        self.code == UNKNOWN_TRANSACTION
    }

    pub fn is_too_cheap(&self) -> bool {
        TOO_CHEAP.contains(&self.code)
    }

    pub fn is_rejected(&self) -> bool {
        REJECTED.contains(&self.code)
    }
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        let text = format!("{}: {}", fault.message, innermost(&fault.data));
        if REFUSALS.contains(&fault.code) {
            Error::Refused(text)
        } else {
            Error::Unreachable(text)
        }
    }
}

/// What a failed execution says is wrapped once for every contract that was called.
fn innermost(data: &Value) -> String {
    let mut data = data.get("execution_error").unwrap_or(data);
    while let Some(inner) = data.get("error") {
        data = inner;
    }
    match data {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

impl Rpc {
    pub fn new(url: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT)
            .timeout(REQUEST)
            .build()
            .map_err(unreachable)?;
        Ok(Self {
            url: url.to_owned(),
            http,
        })
    }

    /// The outer result says whether there was an answer, the inner one what it was.
    pub async fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<std::result::Result<Value, Fault>> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = patience::send(|| self.http.post(&self.url).json(&body)).await;
        let mut answer: Value = response
            .and_then(reqwest::Response::error_for_status)
            .map_err(unreachable)?
            .json()
            .await
            .map_err(unreachable)?;
        if let Some(fault) = answer.get_mut("error") {
            return Ok(Err(parse(fault.take())?));
        }
        match answer.get_mut("result") {
            Some(result) => Ok(Ok(result.take())),
            None => Err(Error::Unreachable(format!("{method}: no result"))),
        }
    }

    pub async fn get<T: for<'a> Deserialize<'a>>(&self, method: &str, params: Value) -> Result<T> {
        parse(self.request(method, params).await??)
    }

    pub async fn call(
        &self,
        contract: Felt,
        selector: Felt,
        calldata: &[Felt],
        block: Value,
    ) -> Result<Vec<Felt>> {
        let request = json!({
            "contract_address": contract,
            "entry_point_selector": selector,
            "calldata": calldata,
        });
        let params = json!({ "request": request, "block_id": block });
        self.get("starknet_call", params).await
    }
}

pub(super) fn parse<T: for<'a> Deserialize<'a>>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| Error::Unreachable(format!("bad answer: {e}")))
}

fn unreachable(error: reqwest::Error) -> Error {
    Error::Unreachable(crate::reason(error))
}
