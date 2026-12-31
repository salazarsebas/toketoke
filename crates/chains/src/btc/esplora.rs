//! An Esplora server over HTTP, such as `https://mempool.space/signet/api`.

use std::{str::FromStr, time::Duration};

use bitcoin::{BlockHash, OutPoint, ScriptBuf, Txid};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::{Chain, Error, Received, Result, Tip};
use crate::patience;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct Esplora {
    http: reqwest::Client,
    base: String,
}

#[derive(Deserialize)]
struct Status {
    confirmed: bool,
    block_height: Option<u32>,
}

#[derive(Deserialize)]
struct Tx {
    txid: Txid,
    vout: Vec<Out>,
    status: Status,
}

#[derive(Deserialize)]
struct Out {
    scriptpubkey: String,
    value: u64,
}

#[derive(Deserialize)]
struct Spend {
    spent: bool,
    status: Option<Status>,
}

impl Esplora {
    pub fn new(base: &str) -> Self {
        Esplora {
            http: reqwest::Client::new(),
            base: base.trim_end_matches('/').into(),
        }
    }

    /// `None` for a 404.
    async fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let url = format!("{}{path}", self.base);
        let lost = |e: reqwest::Error| Error::Unanswered {
            what: path.into(),
            reason: crate::reason(e),
        };
        let mut tries = 0;
        loop {
            let response = self.http.get(&url).timeout(TIMEOUT).send().await;
            let again = match &response {
                Ok(r) => patience::is_busy(r) || r.status().is_server_error(),
                Err(_) => true,
            };
            if again && tries < patience::RETRIES {
                tokio::time::sleep(patience::wait(tries, response.as_ref().ok())).await;
                tries += 1;
                continue;
            }
            let response = response.map_err(lost)?;
            if response.status().as_u16() == 404 {
                return Ok(None);
            }
            let body = response
                .error_for_status()
                .map_err(lost)?
                .bytes()
                .await
                .map_err(lost)?;
            return Ok(Some(body.to_vec()));
        }
    }

    async fn need(&self, path: &str) -> Result<Vec<u8>> {
        self.get(path).await?.ok_or_else(|| Error::Declined {
            what: path.into(),
            reason: "not found".into(),
        })
    }

    async fn text<T: FromStr>(&self, path: &str) -> Result<T> {
        let body = self.need(path).await?;
        let text = String::from_utf8_lossy(&body);
        text.trim().parse().map_err(|_| Error::Unanswered {
            what: path.into(),
            reason: "unreadable".into(),
        })
    }

    async fn json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let body = self.need(path).await?;
        serde_json::from_slice(&body).map_err(|e| Error::Unanswered {
            what: path.into(),
            reason: e.to_string(),
        })
    }

    async fn post(&self, path: &str, body: String) -> Result<String> {
        let lost = |e: reqwest::Error| Error::Unanswered {
            what: path.into(),
            reason: crate::reason(e),
        };
        let url = format!("{}{path}", self.base);
        let response = self
            .http
            .post(url)
            .timeout(TIMEOUT)
            .body(body)
            .send()
            .await
            .map_err(lost)?;
        let status = response.status();
        let text = response.text().await.map_err(lost)?;
        match status {
            s if s.is_success() => Ok(text),
            s => Err(Error::Declined {
                what: path.into(),
                reason: format!("{s}: {text}"),
            }),
        }
    }
}

impl Chain for Esplora {
    async fn tip(&self) -> Result<Tip> {
        let hash: BlockHash = self.text("/blocks/tip/hash").await?;
        #[derive(Deserialize)]
        struct Block {
            height: u32,
        }
        let block: Block = self.json(&format!("/block/{hash}")).await?;
        Ok(Tip {
            height: block.height,
            hash,
        })
    }

    async fn block_hash(&self, height: u32) -> Result<BlockHash> {
        self.text(&format!("/block-height/{height}")).await
    }

    async fn header(&self, hash: &BlockHash) -> Result<[u8; 80]> {
        let path = format!("/block/{hash}/header");
        let text: String = self.text(&path).await?;
        let bytes = hex::decode(text).ok().and_then(|b| b.try_into().ok());
        bytes.ok_or_else(|| Error::Unanswered {
            what: path,
            reason: "not a header".into(),
        })
    }

    async fn raw_block(&self, hash: &BlockHash) -> Result<Vec<u8>> {
        self.need(&format!("/block/{hash}/raw")).await
    }

    async fn raw_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>> {
        self.get(&format!("/tx/{txid}/raw")).await
    }

    async fn tx_height(&self, txid: &Txid) -> Result<Option<Option<u32>>> {
        let path = format!("/tx/{txid}/status");
        // Esplora answers "not confirmed" for a transaction it has never seen.
        if self.get(&format!("/tx/{txid}/hex")).await?.is_none() {
            return Ok(None);
        }
        let status: Status = self.json(&path).await?;
        Ok(Some(
            status.confirmed.then_some(status.block_height).flatten(),
        ))
    }

    async fn is_unspent(&self, outpoint: &OutPoint) -> Result<bool> {
        if self.raw_tx(&outpoint.txid).await?.is_none() {
            return Ok(false);
        }
        let spend: Spend = self
            .json(&format!("/tx/{}/outspend/{}", outpoint.txid, outpoint.vout))
            .await?;
        Ok(!spend.spent)
    }

    async fn is_spent_in_block(&self, outpoint: &OutPoint) -> Result<bool> {
        let spend: Spend = self
            .json(&format!("/tx/{}/outspend/{}", outpoint.txid, outpoint.vout))
            .await?;
        Ok(spend.spent && spend.status.is_some_and(|s| s.confirmed))
    }

    /// The newest 50 mined transactions and all waiting ones: enough for a deposit address.
    async fn history(&self, script: &ScriptBuf) -> Result<Vec<Received>> {
        let hash = Sha256::digest(script.as_bytes());
        let txs: Vec<Tx> = self
            .json(&format!("/scripthash/{}/txs", hex::encode(hash)))
            .await?;
        let wanted = hex::encode(script.as_bytes());
        let mut found = Vec::new();
        for tx in txs {
            for (vout, out) in (0u32..).zip(&tx.vout) {
                if out.scriptpubkey == wanted {
                    let outpoint = OutPoint {
                        txid: tx.txid,
                        vout,
                    };
                    let spend: Spend = self
                        .json(&format!("/tx/{}/outspend/{vout}", tx.txid))
                        .await?;
                    let height = tx
                        .status
                        .confirmed
                        .then_some(tx.status.block_height)
                        .flatten();
                    found.push(Received {
                        outpoint,
                        sats: out.value,
                        height,
                        spent: spend.spent,
                    });
                }
            }
        }
        Ok(found)
    }

    async fn broadcast(&self, raw: &[u8]) -> Result<Txid> {
        let text = self.post("/tx", hex::encode(raw)).await?;
        let id = Txid::from_str(text.trim());
        id.map_err(|_| Error::Unanswered {
            what: "/tx".into(),
            reason: text,
        })
    }

    async fn broadcast_package(&self, parent: &[u8], child: &[u8]) -> Result<()> {
        let body = serde_json::json!([hex::encode(parent), hex::encode(child)]).to_string();
        // mempool.space has it under /v1, plain Esplora does not.
        let path = if self.base.contains("mempool.space") {
            "/v1/txs/package"
        } else {
            "/txs/package"
        };
        let text = self.post(path, body).await?;
        let reply: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| Error::Unanswered {
                what: path.into(),
                reason: e.to_string(),
            })?;
        match reply["package_msg"].as_str() {
            Some("success") => Ok(()),
            _ => Err(Error::Declined {
                what: path.into(),
                reason: text,
            }),
        }
    }
}
