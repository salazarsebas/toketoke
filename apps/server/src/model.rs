//! The words and shapes shared by the API and the worker.

use std::sync::Arc;

use serde_json::{Value, json};
use sqlx::postgres::PgConnection;
use sqlx::{FromRow, Row};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::chain::{Bridge, FeeWallet};
use crate::routes::{self, Route};

/// The Bitcoin test chain this server follows: the public signet, or a lab's own regtest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bitcoin {
    #[default]
    Signet,
    Regtest,
}

impl Bitcoin {
    /// Its CAIP-2 id.
    pub fn chain(self) -> &'static str {
        match self {
            Self::Signet => "bip122:00000008819873e925422c1ff0f99f7c",
            Self::Regtest => "bip122:0f9188f13cb7b2c71f2a335e3a4fc328",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Signet => "Bitcoin signet",
            Self::Regtest => "Bitcoin regtest",
        }
    }

    /// How an ordinary address of one key starts.
    pub fn address_start(self) -> &'static str {
        match self {
            Self::Signet => "tb1q",
            Self::Regtest => "bcrt1q",
        }
    }
}

impl std::str::FromStr for Bitcoin {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "signet" => Ok(Self::Signet),
            "regtest" => Ok(Self::Regtest),
            _ => Err("BITCOIN_NETWORK is signet or regtest"),
        }
    }
}

pub const STELLAR: &str = "stellar:testnet";
pub const BITCOIN_DECIMALS: u32 = 8;
pub const STELLAR_DECIMALS: u32 = 7;
/// One token unit on Stellar is ten satoshis.
pub const SATS_PER_UNIT: i64 = 10;

pub const FINAL: [&str; 3] = ["completed", "refunded", "expired"];
pub const STATUSES: [&str; 10] = [
    "awaiting_funds",
    "confirming",
    "authorizing",
    "settling",
    "action_required",
    "on_hold",
    "refunding",
    "completed",
    "refunded",
    "expired",
];

/// The bridge's fee on `sats`, as the contract computes it: the rate in whole token units, never below the floor.
pub fn fee_sats(bridge: &Bridge, sats: i64) -> i64 {
    let amount = u128::try_from(sats / SATS_PER_UNIT).unwrap_or(0);
    let rate = amount * u128::from(bridge.fee_basis_points) / 10_000;
    let rate = i64::try_from(rate)
        .unwrap_or(i64::MAX / SATS_PER_UNIT)
        .saturating_mul(SATS_PER_UNIT);
    rate.max(i64::try_from(bridge.fee_floor_sats).unwrap_or(i64::MAX))
}

pub fn amount(sats: i64, decimals: u32) -> Value {
    let units = if decimals == STELLAR_DECIMALS {
        sats / SATS_PER_UNIT
    } else {
        sats
    };
    json!({ "units": units.to_string(), "decimals": decimals })
}

pub fn rfc3339(at: OffsetDateTime) -> String {
    let at = at.replace_nanosecond(0).unwrap_or(at);
    at.format(&Rfc3339).unwrap_or_default()
}

const DIGITS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// `tr_` and 26 characters that sort like the uuid, so by time of creation.
pub fn public_id(prefix: &str, id: Uuid) -> String {
    let n = id.as_u128();
    let tail = (0..26)
        .rev()
        .map(|i| char::from(DIGITS[usize::try_from((n >> (i * 5)) & 31).unwrap_or(0)]));
    format!("{prefix}_{}", tail.collect::<String>())
}

pub fn parse_id(prefix: &str, text: &str) -> Option<Uuid> {
    let tail = text.strip_prefix(prefix)?.strip_prefix('_')?;
    if tail.len() != 26 || tail.as_bytes()[0] > b'7' {
        return None;
    }
    let mut n: u128 = 0;
    for c in tail.bytes() {
        n = (n << 5) | u128::try_from(DIGITS.iter().position(|d| *d == c)?).ok()?;
    }
    Some(Uuid::from_u128(n))
}

/// Bitcoin shows transaction ids in reverse byte order.
pub fn bitcoin_hex(txid: &[u8]) -> String {
    let mut b = txid.to_vec();
    b.reverse();
    hex::encode(b)
}

pub fn bytes32(b: &[u8]) -> [u8; 32] {
    <[u8; 32]>::try_from(b).unwrap_or_default()
}

/// A row of `transfers` with its deposit address, if it has one.
#[derive(Debug, FromRow)]
pub struct Transfer {
    pub id: Uuid,
    pub client_id: i32,
    pub request_hash: Vec<u8>,
    pub direction: String,
    pub status: String,
    pub step: Option<String>,
    pub call_arguments: Option<sqlx::types::Json<Value>>,
    pub reason: Option<String>,
    pub amount: i64,
    pub sent: Option<i64>,
    pub fee: i64,
    pub received: Option<i64>,
    pub stellar_address: String,
    pub external_address: Option<String>,
    pub deposit_address_id: Option<i32>,
    pub withdrawal_id: Option<Vec<u8>>,
    pub message_id: Option<Vec<u8>>,
    pub source_tx: Option<Vec<u8>>,
    pub source_index: Option<i32>,
    pub source_height: Option<i64>,
    pub dest_tx: Option<Vec<u8>>,
    pub dest_height: Option<i64>,
    pub refund_tx: Option<Vec<u8>>,
    pub refund_height: Option<i64>,
    pub version: i32,
    pub expires_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub address: Option<String>,
    pub refund_address: Option<String>,
    pub salt: Option<i64>,
    pub version_of_keys: Option<i64>,
    pub witness_script: Option<Vec<u8>>,
    /// `btc`, or the asset of a route.
    pub asset: String,
    pub route_commit: Option<Vec<u8>>,
    pub route_address: Option<String>,
    pub route_salt: Option<i64>,
    pub route_refund: Option<Vec<u8>>,
    pub route_refund_address: Option<String>,
    pub route_inner: Option<Vec<u8>>,
    pub route_memo: Option<String>,
}

/// Start of every query that returns a `Transfer`.
pub const SELECT: &str = "SELECT t.*, a.address, a.refund_address, a.salt, a.version AS version_of_keys, a.witness_script, \
     r.address AS route_address, r.salt AS route_salt, r.refund AS route_refund, \
     r.refund_address AS route_refund_address, r.inner_commit AS route_inner, r.memo AS route_memo \
     FROM transfers t LEFT JOIN deposit_addresses a ON a.id = t.deposit_address_id \
     LEFT JOIN route_addresses r ON r.asset IN (t.asset, 'retired:' || t.asset) AND r.commit = t.route_commit";

/// The block explorer page of a transaction, where the chain has one. Bitcoin ids are given in internal byte order.
pub fn explorer(chain: &str, tx: &[u8]) -> Option<String> {
    if chain == STELLAR {
        Some(format!(
            "https://stellar.expert/explorer/testnet/tx/{}",
            hex::encode(tx)
        ))
    } else {
        (chain == Bitcoin::Signet.chain())
            .then(|| format!("https://mempool.space/signet/tx/{}", bitcoin_hex(tx)))
    }
}

/// What a view needs from the chains, as last read.
#[derive(Default)]
pub struct Context {
    pub bitcoin: Bitcoin,
    pub bridge: Option<Bridge>,
    pub bitcoin_height: i64,
    /// The fee wallet cannot pay for a payout, so nobody should be asked to send tokens.
    pub unfunded: bool,
    pub routes: Vec<Arc<Route>>,
}

impl Context {
    pub async fn load(db: &mut PgConnection, bitcoin: Bitcoin) -> sqlx::Result<Self> {
        let rows = sqlx::query(
            "SELECT name, value FROM snapshots WHERE name IN ('bridge','bitcoin','fee_wallet')",
        )
        .fetch_all(db)
        .await?;
        let mut c = Self {
            bitcoin,
            ..Self::default()
        };
        for row in rows {
            let value: sqlx::types::Json<Value> = row.try_get("value")?;
            match row.try_get::<String, _>("name")?.as_str() {
                "bridge" => c.bridge = serde_json::from_value(value.0).ok(),
                "fee_wallet" => {
                    let wallet = serde_json::from_value::<FeeWallet>(value.0);
                    c.unfunded = wallet.is_ok_and(|w| w.missing() > 0);
                }
                _ => c.bitcoin_height = value.0["height"].as_i64().unwrap_or(0),
            }
        }
        Ok(c)
    }

    pub fn confirmations(&self) -> i64 {
        self.bridge
            .as_ref()
            .map_or(3, |b| i64::from(b.confirmations))
    }

    /// The transaction of a route's network. Its id is stored as that network writes it, and it is only stored once it
    /// cannot be undone, or else the transfer is not completed yet.
    fn route_transaction(route: &Route, hash: &[u8], done: bool) -> Value {
        let hash = String::from_utf8_lossy(hash);
        json!({ "chain": route.deployment.chain, "hash": hash, "index": null, "confirmations": u8::from(done),
                "required_confirmations": 1, "url": route.explorer(&hash) })
    }

    fn transaction(
        &self,
        chain: &str,
        hash: &[u8],
        index: Option<i32>,
        height: Option<i64>,
    ) -> Value {
        let url = explorer(chain, hash);
        let (hash, confirmations, required) = if chain == self.bitcoin.chain() {
            let hash = bitcoin_hex(hash);
            let count = height.map_or(0, |h| (self.bitcoin_height - h + 1).max(0));
            (hash, count, self.confirmations())
        } else {
            let hash = hex::encode(hash);
            // A ledger is final when it closes.
            (hash, 1, 1)
        };
        json!({ "chain": chain, "hash": hash, "index": index, "confirmations": confirmations,
                "required_confirmations": required, "url": url })
    }

    /// What the user has to do, if anything.
    fn next_action(&self, t: &Transfer) -> Value {
        let Some(bridge) = &self.bridge else {
            return Value::Null;
        };
        if self.held_back(t) {
            return Value::Null;
        }
        let deposit = t.direction == "deposit";
        match (t.status.as_str(), t.reason.as_deref()) {
            ("awaiting_funds", _) if deposit => {
                let Some(address) = &t.address else {
                    return Value::Null;
                };
                json!({
                    "type": "send_to_address",
                    "amount": amount(t.amount, BITCOIN_DECIMALS),
                    "deposit_address": {
                        "address": address,
                        "recipient": t.stellar_address,
                        "refund_address": t.refund_address,
                        "minimum": amount(i64::try_from(bridge.minimum_sats).unwrap_or(i64::MAX), BITCOIN_DECIMALS),
                        "derivation": { "type": "bitcoin_p2wsh", "version": t.version_of_keys, "salt": t.salt },
                    },
                })
            }
            ("awaiting_funds", _) => match &t.call_arguments {
                Some(arguments) => json!({
                    "type": "invoke_stellar_contract",
                    "chain": STELLAR,
                    "contract": bridge.bridge_contract,
                    "function": "request",
                    "arguments": arguments.0,
                }),
                None => Value::Null,
            },
            (_, Some("trustline_missing")) => json!({
                "type": "add_trustline",
                "chain": STELLAR,
                "account": t.stellar_address,
                "asset": bridge.token_asset,
            }),
            ("on_hold", Some("below_minimum" | "too_old")) if deposit => {
                match (&t.witness_script, t.source_height) {
                    (Some(script), Some(height)) => json!({
                        "type": "claim_refund",
                        "opens_at_height": height + i64::from(bridge.refund_blocks),
                        "witness_script": hex::encode(script),
                    }),
                    _ => Value::Null,
                }
            }
            _ => Value::Null,
        }
    }

    fn route_next_action(&self, route: &Route, t: &Transfer) -> Value {
        let d = &route.deployment;
        match (t.status.as_str(), t.reason.as_deref()) {
            ("awaiting_funds", _) if t.direction == "deposit" => {
                // An address of an earlier deployment has no refund, and nobody should pay it.
                let (Some(address), Some(commit), Some(refund), Some(inner)) = (
                    &t.route_address,
                    &t.route_commit,
                    &t.route_refund,
                    &t.route_inner,
                ) else {
                    return Value::Null;
                };
                json!({
                    "type": "send_to_address",
                    "amount": route.amount(u64::try_from(t.amount).unwrap_or(0), d.decimals),
                    "deposit_address": {
                        "address": address,
                        "recipient": t.stellar_address,
                        "refund_address": t.route_refund_address,
                        "minimum": route.amount(d.rules.minimum, d.decimals),
                        "derivation": { "type": "vault", "salt": t.route_salt, "memo": t.route_memo,
                            "refund": hex::encode(refund), "inner": hex::encode(inner),
                            "commit": hex::encode(commit) },
                    },
                })
            }
            ("awaiting_funds", _) => match &t.call_arguments {
                Some(arguments) => json!({
                    "type": "invoke_stellar_contract",
                    "chain": STELLAR,
                    "contract": d.contracts.gateway,
                    "function": "withdraw",
                    "arguments": arguments.0,
                }),
                None => Value::Null,
            },
            (_, Some("trustline_missing")) => json!({
                "type": "add_trustline",
                "chain": STELLAR,
                "account": t.stellar_address,
                "asset": d.token_asset,
            }),
            _ => Value::Null,
        }
    }

    /// The transaction with which the depositor takes back what is at the address, as long as the vault has not
    /// shown a sweep for this transfer.
    fn route_refund(route: &Route, t: &Transfer) -> Value {
        let word = |b: &Option<Vec<u8>>| b.as_deref().map(bytes32);
        match (word(&t.route_inner), word(&t.route_refund)) {
            (Some(inner), Some(refund)) if t.direction == "deposit" && t.message_id.is_none() => {
                route.courier.refund(&inner, &refund)
            }
            _ => Value::Null,
        }
    }

    /// A withdrawal that has not been signed yet, while we could not pay it out.
    fn held_back(&self, t: &Transfer) -> bool {
        self.unfunded
            && t.asset == "btc"
            && t.direction == "withdrawal"
            && t.status == "awaiting_funds"
    }

    pub fn view(&self, t: &Transfer) -> Value {
        let deposit = t.direction == "deposit";
        let route = routes::find(&self.routes, &t.asset);
        let (external, external_decimals) = route.map_or_else(
            || (self.bitcoin.chain(), BITCOIN_DECIMALS),
            |r| (r.deployment.chain.as_str(), r.deployment.decimals),
        );
        let (source, destination) = if deposit {
            (external, STELLAR)
        } else {
            (STELLAR, external)
        };
        let (source_decimals, decimals) = if deposit {
            (external_decimals, STELLAR_DECIMALS)
        } else {
            (STELLAR_DECIMALS, external_decimals)
        };
        // For a route the columns hold units.
        let amount = |n: i64, decimals| match route {
            Some(route) => route.amount(u64::try_from(n).unwrap_or(0), decimals),
            None => amount(n, decimals),
        };
        let recipient = if deposit {
            Some(&t.stellar_address)
        } else {
            t.external_address.as_ref()
        };
        let sender = if deposit {
            None
        } else {
            Some(&t.stellar_address)
        };
        let refund_address = if deposit {
            t.refund_address
                .clone()
                .or_else(|| t.route_refund_address.clone())
        } else {
            Some(t.stellar_address.clone())
        };
        // Deposits are credited in whole token units.
        let units = |sats: i64| match route {
            Some(_) => sats,
            None => sats / SATS_PER_UNIT * SATS_PER_UNIT,
        };
        let expected = (units(t.sent.unwrap_or(t.amount)) - t.fee).max(0);
        let transaction = |chain: &str, hash: &[u8], index, height| match route {
            Some(route) if chain != STELLAR => {
                // A source is stored once the vault has it for good.
                let done = chain == source || t.status == "completed";
                Self::route_transaction(route, hash, done)
            }
            _ => self.transaction(chain, hash, index, height),
        };
        let next_action = match route {
            Some(route) => self.route_next_action(route, t),
            None => self.next_action(t),
        };
        json!({
            "id": public_id("tr", t.id),
            "version": t.version,
            "direction": t.direction,
            "asset": t.asset,
            "source_chain": source,
            "destination_chain": destination,
            "status": t.status,
            "step": t.step,
            "final": FINAL.contains(&t.status.as_str()),
            "reason": if self.held_back(t) { Some("fee_wallet_empty") } else { t.reason.as_deref() },
            "amounts": {
                "sent": t.sent.map(|s| amount(s, source_decimals)),
                "fee": amount(t.fee, decimals),
                "expected": amount(expected, decimals),
                "received": t.received.map(|r| amount(r, decimals)),
            },
            "sender": sender,
            "recipient": recipient,
            "refund_address": refund_address,
            "next_action": next_action,
            "refund": route.map_or(Value::Null, |r| Self::route_refund(r, t)),
            "source_transaction": t.source_tx.as_ref()
                .map(|h| transaction(source, h, t.source_index, t.source_height)),
            "destination_transaction": t.dest_tx.as_ref()
                .map(|h| transaction(destination, h, None, t.dest_height)),
            "refund_transaction": t.refund_tx.as_ref()
                .map(|h| transaction(source, h, None, t.refund_height)),
            "message_id": t.message_id.as_ref().map(hex::encode),
            "estimated_completion_at": Value::Null,
            "expires_at": t.expires_at.map(rfc3339),
            "created_at": rfc3339(t.created_at),
            "updated_at": rfc3339(t.updated_at),
        })
    }
}
