//! The server's side of the conversation. A guardian calls out, nobody calls in, and nothing here is believed: it only
//! says where to look. Txids are written as Bitcoin tools show them.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use toketoke_chains::{
    bridge,
    btc::bitcoin::{OutPoint, Txid},
};

use crate::route::Terms;

/// More than all that the server offers at once, and little enough to hold.
const MOST_BYTES: usize = 2 << 20;

#[derive(Debug, Default, Deserialize)]
pub struct Work {
    #[serde(default)]
    pub deposits: Vec<Deposit>,
    /// Txids of payouts that lack signatures.
    #[serde(default)]
    pub orders: Vec<String>,
    /// Coins at deposit addresses of vaults on other networks, which wait to be taken in.
    #[serde(default)]
    pub sweeps: Vec<Sweep>,
    /// Deposits of those vaults.
    #[serde(default)]
    pub credits: Vec<Credit>,
    /// Withdrawals through their gateways.
    #[serde(default)]
    pub releases: Vec<Release>,
    /// Burns on Thruput that the escrow has to pay for.
    #[serde(default)]
    pub burns: Vec<Burn>,
}

#[derive(Debug, Deserialize)]
pub struct Burn {
    /// `C...`.
    pub escrow: String,
    pub number: u64,
}

/// What a deposit address stands for.
#[derive(Debug, Deserialize)]
pub struct RouteTerms {
    pub to: String,
    pub salt: u32,
    /// Whose the coins are, if `to` is an account that an exchange shares among its customers. A decimal number of 64
    /// bits, as text, because JavaScript would round it.
    #[serde(default)]
    pub memo: Option<String>,
    /// The address on the vault's network that can take the coins back. Hex, 32 bytes.
    pub refund: String,
}

impl RouteTerms {
    /// `None` if they are not written as agreed.
    pub fn parse(&self) -> Option<Terms<'_>> {
        let memo = match &self.memo {
            None => None,
            Some(text) => {
                let memo: u64 = text.parse().ok()?;
                // One way to write each, without a sign or zeros in front.
                Some(memo).filter(|memo| memo.to_string() == *text)?;
                Some(memo)
            }
        };
        Some(Terms {
            to: &self.to,
            salt: self.salt,
            memo,
            refund: word(&self.refund)?,
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct Sweep {
    pub asset: String,
    pub gateway: String,
    /// Hex, 32 bytes.
    pub commit: String,
    pub terms: RouteTerms,
}

#[derive(Debug, Deserialize)]
pub struct Credit {
    pub asset: String,
    pub gateway: String,
    /// Hex, 32 bytes.
    pub id: String,
    /// The transaction that moved the coins into the vault.
    pub tx: String,
    pub terms: RouteTerms,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    pub asset: String,
    pub gateway: String,
    /// Hex, 32 bytes.
    pub id: String,
}

/// `None` if it is not written as agreed.
pub fn word(text: &str) -> Option<[u8; 32]> {
    let mut word = [0; 32];
    hex::decode_to_slice(text, &mut word).ok()?;
    Some(word)
}

/// To `route-attestations`.
#[derive(Serialize)]
pub struct RouteAttestation<'a> {
    pub asset: &'a str,
    pub id: &'a str,
    pub guardian_set: u32,
    pub expiry: u64,
    pub key: String,
    pub signature: String,
}

/// To `burn-attestations`.
#[derive(Serialize)]
pub struct BurnAttestation<'a> {
    pub escrow: &'a str,
    pub number: u64,
    pub guardian_set: u32,
    pub expiry: u64,
    pub key: String,
    pub signature: String,
}

/// To `route-sweeps`.
#[derive(Serialize)]
pub struct SweepSignature<'a> {
    pub asset: &'a str,
    pub commit: &'a str,
    /// Set number of the vault that it is signed for.
    pub guardian_set: u32,
    pub expiry: u64,
    pub guardian: String,
    pub signature: String,
}

/// To `route-lives`: the signature of a proposal that names the vault's current groups again. Nobody asks for it.
#[derive(Serialize)]
pub struct LifeSignature<'a> {
    pub gateway: &'a str,
    /// Set number of the vault that it is signed for.
    pub guardian_set: u32,
    pub expiry: u64,
    pub guardian: String,
    pub signature: String,
}

/// To `route-signatures`.
#[derive(Serialize)]
pub struct RouteSignature<'a> {
    pub asset: &'a str,
    pub id: &'a str,
    /// Set number of the vault that it is signed for. After a change of keys the same release is signed again.
    pub guardian_set: u32,
    pub guardian: String,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
pub struct Deposit {
    pub txid: String,
    pub vout: u32,
    pub terms: WireTerms,
}

#[derive(Debug, Deserialize)]
pub struct WireTerms {
    pub version: u32,
    pub to: String,
    pub salt: u32,
    /// Hex, 20 bytes.
    pub refund: String,
}

impl Deposit {
    /// `None` if it is not written as agreed.
    pub fn parse(&self) -> Option<(OutPoint, bridge::Terms)> {
        let txid: Txid = self.txid.parse().ok()?;
        let mut refund = [0; 20];
        hex::decode_to_slice(&self.terms.refund, &mut refund).ok()?;
        let terms = bridge::Terms {
            version: self.terms.version,
            to: self.terms.to.clone(),
            salt: self.terms.salt,
            refund,
        };
        Some((
            OutPoint {
                txid,
                vout: self.vout,
            },
            terms,
        ))
    }
}

#[derive(Serialize)]
pub struct Attestation<'a> {
    pub txid: &'a str,
    pub vout: u32,
    pub guardian_set: u32,
    pub expiry: u64,
    pub key: String,
    pub signature: String,
}

#[derive(Serialize)]
pub struct Signatures<'a> {
    pub order: &'a str,
    pub key: String,
    pub signatures: Vec<String>,
}

pub struct Server {
    http: reqwest::Client,
    url: String,
}

impl Server {
    pub fn new(url: &str) -> Self {
        Server {
            http: reqwest::Client::new(),
            url: url.trim_end_matches('/').into(),
        }
    }

    pub async fn work(&self) -> Result<Work, String> {
        let request = self.http.get(format!("{}/relay/v1/work", self.url));
        let response = request.timeout(Duration::from_secs(30)).send().await;
        let response = response
            .and_then(reqwest::Response::error_for_status)
            .map_err(toketoke_chains::reason)?;
        serde_json::from_slice(&read(response).await?).map_err(|e| e.to_string())
    }

    pub async fn hand_in<T: Serialize>(&self, what: &str, body: &T) -> Result<(), String> {
        let request = self
            .http
            .post(format!("{}/relay/v1/{what}", self.url))
            .json(body);
        let response = request
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(toketoke_chains::reason)?;
        let status = response.status();
        match status.is_success() {
            true => Ok(()),
            false => {
                let said = read(response).await.unwrap_or_default();
                Err(format!(
                    "{status}: {}",
                    line(&String::from_utf8_lossy(&said))
                ))
            }
        }
    }
}

async fn read(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(toketoke_chains::reason)? {
        bytes.extend_from_slice(&part);
        if bytes.len() > MOST_BYTES {
            return Err("its answer is too long".into());
        }
    }
    Ok(bytes)
}

/// The server's words for the log. With a line break they could pass for a line of ours.
pub fn line(text: &str) -> String {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    text.chars().take(300).map(plain).collect()
}
