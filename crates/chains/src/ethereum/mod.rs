//! The vault on Ethereum, over JSON-RPC.
//!
//! Final is what the block tag `finalized` says. Everything that guardians sign for is read at or below it, and the
//! number of that block is asked for first, so that a log or receipt that comes after it cannot be of a lost branch.

mod codec;
mod rpc;

use async_trait::async_trait;
use bitcoin::secp256k1::SecretKey;
use serde_json::{Value, json};
use toketoke_attestation::Word;

use self::{
    codec::{Abi, Transaction, keccak},
    rpc::{Rpc, hex_of, odd, quantity, small},
};
use crate::vault::{
    Call, Courier, Deposit, Error, Fate, Groups, Guardians, Keys, Pending, Prepared, Result, Route,
    Vault, guardian, word,
};

const WEI_PER_UNIT: u128 = 100_000_000_000;
/// Blocks that public servers accept in one `eth_getLogs`.
const LOG_SPAN: u64 = 1_000;
/// Such requests in one pass over the deposits.
const LOG_CALLS: u32 = 5;
/// Balances in one batch. Public servers stop at 25, or count each one against their limit.
const BATCH: usize = 20;
/// What we pay the block's builder for each unit of gas, in wei.
const TIP: u128 = 100_000_000;
/// The most we pay for a unit of gas, in wei. While the network asks more, we wait.
const MAX_FEE: u128 = 20_000_000_000;
/// The most gas we pay for. A sweep writes an event for each deposit. A release runs whatever code the recipient has,
/// which without a limit could cost us more than the withdrawal is worth.
///
/// On Sepolia, where new state costs more since EIP-8037, a release takes 211,000 gas, and 399,000 to an address that
/// nobody has used. Before that upgrade it is 120,000 and 146,000.
const SWEEP_GAS: u64 = 5_000_000;
/// For naming or accepting guardians. Twelve names take 786,000 there, mostly to store them.
const KEYS_GAS: u64 = 5_000_000;
const RELEASE_GAS: u64 = 600_000;
/// The vault passes on all the gas it has. Of `RELEASE_GAS`, less the margin of `prepare` and the work of the release
/// itself, at least this much is left for the recipient.
const RECIPIENT_GAS: u64 = 200_000;
/// What the account should have, in millionths of an Ether: two releases at the highest fee, and some more.
const FUNDS: u64 = 30_000;

const DEPOSIT: &str = "Deposit(uint256,bytes32,uint256)";
/// A group of guardians in a call.
const SIGNERS: &str = "(uint256,bytes)";

pub struct Ethereum {
    rpc: Rpc,
    route: Route,
    start: u64,
    key: Option<SecretKey>,
}

impl Ethereum {
    pub fn new(url: &str, route: Route, start: u64, key: Option<[u8; 32]>) -> Result<Self> {
        let key = key
            .map(|k| SecretKey::from_slice(&k))
            .transpose()
            .map_err(|_| Error::Refused("that is no secp256k1 key".into()))?;
        Ok(Ethereum {
            rpc: Rpc::new(url)?,
            route,
            start,
            key,
        })
    }

    fn vault(&self) -> String {
        hex_of(&self.route.vault[12..])
    }

    /// Number and time of the block that `tag` names.
    async fn block(&self, tag: &str) -> Result<Value> {
        let block = self
            .rpc
            .call("eth_getBlockByNumber", json!([tag, false]))
            .await?;
        if block.is_null() {
            return Err(odd("block"));
        }
        Ok(block)
    }

    async fn finalized(&self) -> Result<u64> {
        small(&self.block("finalized").await?["number"])
    }

    /// Calls a view of the vault that returns one word.
    async fn view(&self, data: Vec<u8>, tag: &str) -> Result<Word> {
        let call = json!({ "to": self.vault(), "data": hex_of(&data) });
        rpc::word(&self.rpc.call("eth_call", json!([call, tag])).await?)
    }

    /// What these views answer in the newest block, all in the same one.
    async fn views<const N: usize>(&self, views: [&str; N]) -> Result<[Vec<u8>; N]> {
        let block = self.block("latest").await?["number"].take();
        let params = views.map(|view| {
            let data = hex_of(&codec::call(view, &[]));
            json!([{ "to": self.vault(), "data": data }, block])
        });
        let answers = self.rpc.batch("eth_call", params.into()).await?;
        let answers = answers.iter().map(rpc::bytes).collect::<Result<Vec<_>>>()?;
        answers.try_into().map_err(|_| odd("eth_call"))
    }

    async fn logs(&self, from: u64, to: u64, event: &str) -> Result<Vec<Value>> {
        let filter = json!({
            "address": self.vault(),
            "fromBlock": format!("{from:#x}"),
            "toBlock": format!("{to:#x}"),
            "topics": [hex_of(&keccak(event.as_bytes()))],
        });
        match self.rpc.call("eth_getLogs", json!([filter])).await? {
            Value::Array(logs) => Ok(logs),
            _ => Err(odd("eth_getLogs")),
        }
    }

    async fn balance(&self, address: &str, tag: &str) -> Result<u128> {
        quantity(
            &self
                .rpc
                .call("eth_getBalance", json!([address, tag]))
                .await?,
        )
    }

    /// How many transactions of `address` are in blocks up to `tag`, which is the next nonce.
    async fn count(&self, address: &str, tag: &str) -> Result<u64> {
        small(
            &self
                .rpc
                .call("eth_getTransactionCount", json!([address, tag]))
                .await?,
        )
    }

    async fn base_fee(&self) -> Result<u128> {
        quantity(&self.block("latest").await?["baseFeePerGas"])
    }

    async fn broadcast(&self, envelope: &[u8]) {
        // The node may have it already, or not want it now. Only the receipt and the nonce tell what became of it.
        let _ = self
            .rpc
            .call("eth_sendRawTransaction", json!([hex_of(envelope)]))
            .await;
    }

    fn key(&self) -> Result<&SecretKey> {
        let none = || Error::Refused("no key to send with".into());
        self.key.as_ref().ok_or_else(none)
    }

    fn chain(&self) -> Result<u64> {
        let (_, low) = self.route.network.split_at(24);
        let low = low.try_into().map_err(|_| odd("chain id"))?;
        Ok(u64::from_be_bytes(low))
    }

    /// A transaction whose fee limit is below what blocks ask cannot get in, and would hold up every later one. It is
    /// not dead by itself, so we spend its nonce on a transfer of nothing to ourselves.
    async fn cancel(&self, nonce: u64, tip: u128, max_fee: u128, base: u128) -> Result<()> {
        let key = self.key()?;
        // A node only replaces a transaction for at least a tenth more.
        let more = |old: u128| old + old / 4 + 1;
        let tip = TIP.max(more(tip));
        let max_fee = (2 * base + tip).max(more(max_fee)).min(MAX_FEE);
        if max_fee < base + tip {
            return Ok(());
        }
        let cancel = Transaction {
            chain: self.chain()?,
            nonce,
            tip,
            max_fee,
            gas: 21_000,
            to: codec::widen(&guardian(key)),
            data: Vec::new(),
        };
        self.broadcast(&cancel.sign(key)).await;
        Ok(())
    }

    async fn calldata(&self, call: &Call) -> Result<Vec<u8>> {
        let now = self.guardians().await?;
        let (route, set, current) = (&self.route, now.set, &now.groups);
        let hash = |groups: &Groups| {
            let hash = groups.hash();
            hash.ok_or_else(|| Error::Refused("groups that no vault takes".into()))
        };
        let both = |groups: &Groups, digest: &Word, signatures: &[_]| {
            Ok::<_, Error>([
                Abi::signers(&groups.operators, digest, signatures)?,
                Abi::signers(&groups.cosigners, digest, signatures)?,
            ])
        };
        let (function, args) = match call {
            Call::Sweep {
                commit,
                expiry,
                signatures,
                ..
            } => {
                let digest = route.sweep(*commit, set, *expiry).digest();
                let [operators, cosigners] = both(current, &digest, signatures)?;
                let args = vec![
                    Abi::Word(*commit),
                    Abi::Word(word(*expiry)),
                    operators,
                    cosigners,
                ];
                (format!("sweep(bytes32,uint64,{SIGNERS},{SIGNERS})"), args)
            }
            Call::Release {
                release,
                signatures,
            } => {
                let digest = route.release(release, set).digest();
                let [operators, cosigners] = both(current, &digest, signatures)?;
                let args = vec![
                    Abi::Word(release.id),
                    Abi::Word(release.recipient),
                    Abi::Word(word(release.units)),
                    operators,
                    cosigners,
                ];
                let function = format!("release(bytes32,bytes32,uint256,{SIGNERS},{SIGNERS})");
                (function, args)
            }
            Call::Propose {
                groups,
                expiry,
                signatures,
            } => {
                let digest = route.propose(hash(groups)?, set, *expiry).digest();
                let [operators, cosigners] = both(current, &digest, signatures)?;
                let args = vec![
                    encoded(groups),
                    Abi::Word(word(*expiry)),
                    operators,
                    cosigners,
                ];
                (format!("propose(bytes,uint64,{SIGNERS},{SIGNERS})"), args)
            }
            Call::Accept { expiry, signatures } => {
                let pending = self.keys().await?.pending;
                let next = pending.ok_or_else(|| Error::Refused("no groups are pending".into()))?;
                let next = next.groups;
                let digest = route.accept(hash(&next)?, set, *expiry).digest();
                let [operators, cosigners] = both(&next, &digest, signatures)?;
                let args = vec![Abi::Word(word(*expiry)), operators, cosigners];
                (format!("accept(uint64,{SIGNERS},{SIGNERS})"), args)
            }
            Call::Recover {
                groups,
                expiry,
                signatures,
            } => {
                let digest = route.recover(hash(groups)?, set, *expiry).digest();
                let holders = Abi::signers(&current.recovery, &digest, signatures)?;
                let args = vec![encoded(groups), Abi::Word(word(*expiry)), holders];
                (format!("recover(bytes,uint64,{SIGNERS})"), args)
            }
        };
        Ok(codec::call(&function, &codec::encode(&args)))
    }
}

fn encoded(groups: &Groups) -> Abi {
    Abi::bytes(&groups.encode().unwrap_or_default())
}

/// An answer that is one number.
fn single(answer: &[u8]) -> Result<u64> {
    let word: Word = answer.try_into().map_err(|_| odd("number"))?;
    number_of(&word)
}

fn number_of(word: &Word) -> Result<u64> {
    let (high, low) = word.split_at(24);
    match low.try_into() {
        Ok(low) if high.iter().all(|b| *b == 0) => Ok(u64::from_be_bytes(low)),
        _ => Err(odd("number")),
    }
}

/// Groups in an answer, whose place is the word at `at`.
fn groups_of(answer: &[u8], at: usize) -> Result<Groups> {
    Groups::decode(codec::read_bytes(answer, at)?).ok_or_else(|| odd("groups"))
}

fn guardians_of(groups: &[u8], set: &[u8]) -> Result<Guardians> {
    Ok(Guardians {
        groups: groups_of(groups, 0)?,
        set: u32::try_from(single(set)?).map_err(|_| odd("set number"))?,
    })
}

/// The answer of `pending`: where the groups are, since when, and whether they are a recovery.
fn pending_of(answer: &[u8]) -> Result<Option<Pending>> {
    let (head, _) = answer.as_chunks::<32>();
    let [_, since, recovery, ..] = head else {
        return Err(odd("pending"));
    };
    let (since, recovery) = (number_of(since)?, number_of(recovery)? != 0);
    if since == 0 {
        return Ok(None);
    }
    Ok(Some(Pending {
        groups: groups_of(answer, 0)?,
        since,
        recovery,
    }))
}

/// Whether a node says that the code stopped without a revert, which fails the call just as well. Nodes word it
/// differently and give it no code of its own.
fn halted(why: &str) -> bool {
    let why = why.to_lowercase();
    ["out of gas", "outofgas", "opcode"]
        .iter()
        .any(|words| why.contains(words))
}

fn units(wei: u128) -> Result<u64> {
    u64::try_from(wei / WEI_PER_UNIT).map_err(|_| odd("balance"))
}

/// A log of `Deposit`, with the number and the commit as topics.
fn read_deposit(log: &Value) -> Result<Deposit> {
    Ok(Deposit {
        id: rpc::word(&log["topics"][1])?,
        commit: rpc::word(&log["topics"][2])?,
        units: number_of(&rpc::word(&log["data"])?)?,
        tx: log["transactionHash"]
            .as_str()
            .ok_or_else(|| odd("log"))?
            .to_owned(),
    })
}

#[async_trait]
impl Vault for Ethereum {
    fn route(&self) -> &Route {
        &self.route
    }

    async fn network(&self) -> Result<Word> {
        Ok(word(small(
            &self.rpc.call("eth_chainId", json!([])).await?,
        )?))
    }

    fn parse_address(&self, text: &str) -> Option<Word> {
        codec::parse_address(text)
    }

    fn show_address(&self, address: &Word) -> String {
        codec::show_address(address)
    }

    fn deposit_address(&self, commit: &Word) -> Word {
        codec::deposit_address(&self.route.vault, commit)
    }

    async fn accepts(&self, recipient: &Word) -> Result<bool> {
        let to = hex_of(&recipient[12..]);
        let code = self.rpc.call("eth_getCode", json!([to, "latest"])).await?;
        if rpc::bytes(&code)?.is_empty() {
            return Ok(true);
        }
        let gas = format!("{:#x}", 21_000 + RECIPIENT_GAS);
        let call = json!({ "from": self.vault(), "to": to, "value": "0x1", "gas": gas });
        // A vault without coins could not send even this wei, so for the length of the call it has one.
        let funded = json!({ self.vault(): { "balance": "0x1" } });
        match self
            .rpc
            .call("eth_call", json!([call, "latest", funded]))
            .await
        {
            Ok(_) => Ok(true),
            Err(Error::Refused(_)) => Ok(false),
            Err(Error::Unreachable(why)) if halted(&why) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn refund(&self, inner: &Word, refund: &Word) -> Value {
        let data = codec::call("refund(bytes32,bytes32)", &[*inner, *refund].concat());
        json!({ "to": self.show_address(&self.route.vault), "data": hex_of(&data) })
    }

    async fn guardians(&self) -> Result<Guardians> {
        let [groups, set] = self.views(["groups()", "guardianSet()"]).await?;
        guardians_of(&groups, &set)
    }

    async fn keys(&self) -> Result<Keys> {
        let [groups, set, pending, active, quiet, delay] = self
            .views([
                "groups()",
                "guardianSet()",
                "pending()",
                "active()",
                "quiet()",
                "delay()",
            ])
            .await?;
        Ok(Keys {
            guardians: guardians_of(&groups, &set)?,
            pending: pending_of(&pending)?,
            active: single(&active)?,
            quiet: single(&quiet)?,
            delay: single(&delay)?,
        })
    }

    async fn deposit(&self, id: &Word, tx: &str) -> Result<Option<Deposit>> {
        let hash = tx.strip_prefix("0x").and_then(|h| hex::decode(h).ok());
        if hash.is_none_or(|h| h.len() != 32) {
            return Ok(None);
        }
        let finalized = self.finalized().await?;
        let receipt = self
            .rpc
            .call("eth_getTransactionReceipt", json!([tx]))
            .await?;
        if receipt.is_null() || receipt["status"] != "0x1" {
            return Ok(None);
        }
        if small(&receipt["blockNumber"])? > finalized {
            return Ok(None);
        }
        let vault = self.vault();
        let topic = hex_of(&keccak(DEPOSIT.as_bytes()));
        let id = hex_of(id);
        let log = receipt["logs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|log| {
                let of_vault = log["address"]
                    .as_str()
                    .is_some_and(|a| a.eq_ignore_ascii_case(&vault));
                of_vault && log["topics"][0] == topic.as_str() && log["topics"][1] == id.as_str()
            });
        log.map(read_deposit).transpose()
    }

    async fn released(&self, id: &Word) -> Result<bool> {
        let paid = self
            .view(codec::call("paid(bytes32)", id), "finalized")
            .await?;
        Ok(paid != [0; 32])
    }

    async fn held(&self) -> Result<u64> {
        units(self.balance(&self.vault(), "finalized").await?)
    }

    async fn tip(&self) -> Result<(u64, u64)> {
        let block = self.block("latest").await?;
        Ok((small(&block["number"])?, small(&block["timestamp"])?))
    }

    async fn waiting(&self, commits: &[Word]) -> Result<Vec<u64>> {
        let mut waiting = Vec::with_capacity(commits.len());
        for chunk in commits.chunks(BATCH) {
            let balance = |c| json!([hex_of(&self.deposit_address(c)[12..]), "latest"]);
            let params = chunk.iter().map(balance).collect();
            for wei in self.rpc.batch("eth_getBalance", params).await? {
                waiting.push(units(quantity(&wei)?)?);
            }
        }
        Ok(waiting)
    }

    /// All deposits of the vault, so `known` is not needed. The cursor is the next block to read.
    async fn deposits(
        &self,
        _known: &[(Word, u32)],
        cursor: Option<&str>,
    ) -> Result<(Vec<Deposit>, String)> {
        let mut from = match cursor {
            Some(cursor) => cursor
                .parse()
                .map_err(|_| Error::Refused(format!("{cursor} is no cursor")))?,
            None => self.start,
        };
        let finalized = self.finalized().await?;
        let mut found = Vec::new();
        for _ in 0..LOG_CALLS {
            if from > finalized {
                break;
            }
            let to = finalized.min(from + LOG_SPAN - 1);
            for log in self.logs(from, to, DEPOSIT).await? {
                found.push(read_deposit(&log)?);
            }
            from = to + 1;
        }
        Ok((found, from.to_string()))
    }
}

#[async_trait]
impl Courier for Ethereum {
    fn account(&self) -> String {
        let address = |key| codec::show_address(&codec::widen(&guardian(key)));
        self.key.as_ref().map(address).unwrap_or_default()
    }

    async fn funds(&self) -> Result<(u64, u64)> {
        self.key()?;
        let wei = self.balance(&self.account(), "latest").await?;
        let millionths = u64::try_from(wei / 1_000_000_000_000).map_err(|_| odd("balance"))?;
        Ok((millionths, FUNDS))
    }

    async fn prepare(&self, call: &Call) -> Result<Prepared> {
        let key = self.key()?;
        let data = self.calldata(call).await?;
        let request = json!({ "from": self.account(), "to": self.vault(), "data": hex_of(&data) });
        let estimate = self
            .rpc
            .call("eth_estimateGas", json!([request, "latest"]))
            .await?;
        // What is left of the estimate by the time the block comes may not be enough.
        let gas = small(&estimate)?.saturating_mul(5) / 4;
        let most = match call {
            Call::Sweep { .. } => SWEEP_GAS,
            Call::Release { .. } => RELEASE_GAS,
            Call::Propose { .. } | Call::Accept { .. } | Call::Recover { .. } => KEYS_GAS,
        };
        if gas > most {
            return Err(Error::Refused(format!("the call takes {gas} gas")));
        }
        let base = self.base_fee().await?;
        if base + TIP > MAX_FEE {
            return Err(Error::Unreachable(format!("gas costs {base} wei now")));
        }
        let transaction = Transaction {
            chain: self.chain()?,
            // Of the latest block, so that a transaction that still waits is replaced and not queued behind.
            nonce: self.count(&self.account(), "latest").await?,
            tip: TIP,
            max_fee: (2 * base + TIP).min(MAX_FEE),
            gas,
            to: self.route.vault,
            data,
        };
        let envelope = transaction.sign(key);
        Ok(Prepared {
            tx: hex_of(&keccak(&envelope)),
            envelope,
        })
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        let (nonce, tip, max_fee) =
            Transaction::terms(&tx.envelope).ok_or_else(|| Error::Refused("not ours".into()))?;
        // The counts come first: a nonce that was used before we found no receipt was used by another transaction.
        let account = self.account();
        let used_for_good = self.count(&account, "finalized").await? > nonce;
        let used = self.count(&account, "latest").await? > nonce;
        let receipt = self
            .rpc
            .call("eth_getTransactionReceipt", json!([tx.tx]))
            .await?;
        if !receipt.is_null() {
            return Ok(if receipt["status"] == "0x1" {
                Fate::Applied
            } else {
                Fate::Failed
            });
        }
        if used_for_good {
            return Ok(Fate::Dead);
        }
        if !used {
            self.broadcast(&tx.envelope).await;
            let base = self.base_fee().await?;
            if base > max_fee {
                self.cancel(nonce, tip, max_fee, base).await?;
            }
        }
        Ok(Fate::Open)
    }
}
