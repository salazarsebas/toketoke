//! Bitcoin Core over RPC. The URL carries the credentials and, for [`Chain::history`], the name of a watch-only wallet
//! without private keys: `http://user:password@127.0.0.1:38332/wallet/watch`. The node needs `txindex=1`.

use std::time::Duration;

use bitcoin::{Address, BlockHash, Network, OutPoint, ScriptBuf, Txid};
use serde_json::{Value, json};

use super::{Chain, Error, Received, Result, Tip};

const TIMEOUT: Duration = Duration::from_secs(60);
/// "No such mempool or blockchain transaction".
const NOT_FOUND: i64 = -5;

#[derive(Clone, Debug)]
pub struct Core {
    http: reqwest::Client,
    url: String,
    user: String,
    password: String,
}

impl Core {
    pub fn new(url: &str) -> Self {
        let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
        let (login, host) = rest.rsplit_once('@').unwrap_or(("", rest));
        let (user, password) = login.split_once(':').unwrap_or((login, ""));
        let url = format!("{scheme}://{host}");
        Core {
            http: reqwest::Client::new(),
            url,
            user: user.into(),
            password: password.into(),
        }
    }

    /// One RPC call. Public for what [`Chain`] does not cover, such as mining on regtest.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.try_call(method, params)
            .await?
            .map_err(|(_, reason)| Error::Declined {
                what: method.into(),
                reason,
            })
    }

    async fn try_call(
        &self,
        method: &str,
        params: Value,
    ) -> Result<std::result::Result<Value, (i64, String)>> {
        let lost = |e: reqwest::Error| Error::Unanswered {
            what: method.into(),
            reason: crate::reason(e),
        };
        let body = json!({ "jsonrpc": "1.0", "id": 1, "method": method, "params": params });
        let request = self
            .http
            .post(&self.url)
            .basic_auth(&self.user, Some(&self.password));
        let response = request
            .timeout(TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(lost)?;
        let status = response.status();
        // An error of the call comes with a status 500 and a body that says what it was.
        let mut reply: Value = match response.json().await {
            Ok(reply) => reply,
            Err(e) => {
                return Err(Error::Unanswered {
                    what: method.into(),
                    reason: format!("{status}: {e}"),
                });
            }
        };
        match reply.get("error").filter(|e| !e.is_null()) {
            Some(e) => Ok(Err((
                e["code"].as_i64().unwrap_or(0),
                e["message"].as_str().unwrap_or("").into(),
            ))),
            None => Ok(Ok(reply["result"].take())),
        }
    }

    async fn parsed<T: std::str::FromStr>(&self, method: &str, params: Value) -> Result<T> {
        let value = self.call(method, params).await?;
        value
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| unreadable(method))
    }

    async fn bytes(&self, method: &str, params: Value) -> Result<Vec<u8>> {
        let value = self.call(method, params).await?;
        value
            .as_str()
            .and_then(|s| hex::decode(s).ok())
            .ok_or_else(|| unreadable(method))
    }

    async fn height_of(&self, block: &str) -> Result<Option<u32>> {
        let header = self.call("getblockheader", json!([block])).await?;
        // A block that left the best chain has -1 confirmations.
        let in_chain = header["confirmations"].as_i64().is_some_and(|n| n > 0);
        let height = header["height"]
            .as_u64()
            .and_then(|h| u32::try_from(h).ok());
        Ok(in_chain.then_some(height).flatten())
    }

    /// Makes the wallet of the URL watch `script`, from the first block on.
    async fn watch(&self, address: &Address) -> Result<()> {
        let info = self
            .call("getaddressinfo", json!([address.to_string()]))
            .await?;
        if info["ismine"].as_bool() == Some(true) || info["iswatchonly"].as_bool() == Some(true) {
            return Ok(());
        }
        let desc = format!("addr({address})");
        let sealed = self.call("getdescriptorinfo", json!([desc])).await?;
        let desc = sealed["descriptor"]
            .as_str()
            .ok_or_else(|| unreadable("getdescriptorinfo"))?;
        self.call(
            "importdescriptors",
            json!([[{ "desc": desc, "timestamp": 0 }]]),
        )
        .await?;
        Ok(())
    }
}

fn unreadable(method: &str) -> Error {
    Error::Unanswered {
        what: method.into(),
        reason: "unreadable".into(),
    }
}

pub(super) fn sats(btc: &Value) -> Option<u64> {
    bitcoin::Amount::from_btc(btc.as_f64()?)
        .ok()
        .map(|a| a.to_sat())
}

impl Chain for Core {
    async fn tip(&self) -> Result<Tip> {
        let info = self.call("getblockchaininfo", json!([])).await?;
        let height = info["blocks"].as_u64().and_then(|h| u32::try_from(h).ok());
        let hash = info["bestblockhash"].as_str().and_then(|h| h.parse().ok());
        match (height, hash) {
            (Some(height), Some(hash)) => Ok(Tip { height, hash }),
            _ => Err(unreadable("getblockchaininfo")),
        }
    }

    async fn block_hash(&self, height: u32) -> Result<BlockHash> {
        self.parsed("getblockhash", json!([height])).await
    }

    async fn header(&self, hash: &BlockHash) -> Result<[u8; 80]> {
        let bytes = self
            .bytes("getblockheader", json!([hash.to_string(), false]))
            .await?;
        bytes.try_into().map_err(|_| unreadable("getblockheader"))
    }

    async fn raw_block(&self, hash: &BlockHash) -> Result<Vec<u8>> {
        self.bytes("getblock", json!([hash.to_string(), 0])).await
    }

    async fn raw_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>> {
        match self
            .try_call("getrawtransaction", json!([txid.to_string()]))
            .await?
        {
            Ok(v) => {
                let raw = v.as_str().and_then(|s| hex::decode(s).ok());
                raw.map(Some).ok_or_else(|| unreadable("getrawtransaction"))
            }
            Err((NOT_FOUND, _)) => Ok(None),
            Err((_, reason)) => Err(Error::Declined {
                what: "getrawtransaction".into(),
                reason,
            }),
        }
    }

    async fn tx_height(&self, txid: &Txid) -> Result<Option<Option<u32>>> {
        match self
            .try_call("getrawtransaction", json!([txid.to_string(), 1]))
            .await?
        {
            Ok(tx) => match tx["blockhash"].as_str() {
                Some(block) => Ok(Some(self.height_of(block).await?)),
                None => Ok(Some(None)),
            },
            Err((NOT_FOUND, _)) => Ok(None),
            Err((_, reason)) => Err(Error::Declined {
                what: "getrawtransaction".into(),
                reason,
            }),
        }
    }

    async fn is_unspent(&self, outpoint: &OutPoint) -> Result<bool> {
        let out = self
            .call(
                "gettxout",
                json!([outpoint.txid.to_string(), outpoint.vout, true]),
            )
            .await?;
        Ok(!out.is_null())
    }

    async fn is_spent_in_block(&self, outpoint: &OutPoint) -> Result<bool> {
        // An output that was never mined is not in the set of unspent ones either.
        if self.tx_height(&outpoint.txid).await?.flatten().is_none() {
            return Ok(false);
        }
        let out = self
            .call(
                "gettxout",
                json!([outpoint.txid.to_string(), outpoint.vout, false]),
            )
            .await?;
        Ok(out.is_null())
    }

    /// Needs the watch-only wallet. It reports what was received and is still unspent.
    async fn history(&self, script: &ScriptBuf) -> Result<Vec<Received>> {
        // The address decides which network the node is on only for its spelling.
        let chain = self.call("getblockchaininfo", json!([])).await?;
        let network = match chain["chain"].as_str() {
            Some("regtest") => Network::Regtest,
            Some("main") => Network::Bitcoin,
            _ => Network::Signet,
        };
        let address = Address::from_script(script, network)
            .map_err(|_| unreadable("a script without an address"))?;
        self.watch(&address).await?;
        let tip = self.tip().await?.height;
        let list = self
            .call(
                "listunspent",
                json!([0, 9_999_999, [address.to_string()], true]),
            )
            .await?;
        let mut found = Vec::new();
        for u in list.as_array().into_iter().flatten() {
            let txid = u["txid"].as_str().and_then(|t| t.parse().ok());
            let vout = u["vout"].as_u64().and_then(|v| u32::try_from(v).ok());
            let (Some(txid), Some(vout), Some(sats)) = (txid, vout, sats(&u["amount"])) else {
                return Err(unreadable("listunspent"));
            };
            let depth = u["confirmations"]
                .as_u64()
                .and_then(|c| u32::try_from(c).ok())
                .unwrap_or(0);
            let height = (depth > 0).then(|| (tip + 1).saturating_sub(depth));
            found.push(Received {
                outpoint: OutPoint { txid, vout },
                sats,
                height,
                spent: false,
            });
        }
        Ok(found)
    }

    async fn broadcast(&self, raw: &[u8]) -> Result<Txid> {
        self.parsed("sendrawtransaction", json!([hex::encode(raw)]))
            .await
    }

    async fn broadcast_package(&self, parent: &[u8], child: &[u8]) -> Result<()> {
        let reply = self
            .call(
                "submitpackage",
                json!([[hex::encode(parent), hex::encode(child)]]),
            )
            .await?;
        match reply["package_msg"].as_str() {
            Some("success") => Ok(()),
            _ => Err(Error::Declined {
                what: "submitpackage".into(),
                reason: reply.to_string(),
            }),
        }
    }
}
