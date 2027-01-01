//! The vault on Starknet, over JSON-RPC. The contracts are in `vaults/starknet`.

mod rpc;
mod tx;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use sha3::{Digest, Keccak256};
use starknet_crypto::{Felt, get_public_key};
use toketoke_attestation::Word;

use crate::vault::{
    Call, Courier, Deposit, Error, Fate, Group, Groups, Guardian, Guardians, Keys, Pending,
    Prepared, Result, Route, Signature, Vault,
};
use rpc::{Rpc, parse};
use tx::{Bound, Bounds, ESTIMATE, INVOKE, Invoke, contract_address, execute, selector};

/// What a transaction has to have reached to count. The sequencers can still undo `ACCEPTED_ON_L2` until Ethereum has
/// the block. `ACCEPTED_ON_L1` waits for that, which takes hours.
const WANTED: &str = "ACCEPTED_ON_L2";
/// Class of the contract at a deposit address, from `vaults/starknet/artifacts`. A vault with another one is refused.
const DEPOSIT_CLASS: Felt =
    Felt::from_hex_unchecked("0x6f423be542d86cb4ab99146c4095fcd3ba37ee42bc26d3bd7a53da1ca77de56");
/// Fri in one unit of the token on Stellar.
const UNIT: u128 = 100_000_000_000;
/// Fri in a millionth of a STRK.
const MILLIONTH: u128 = 1_000_000_000_000;
/// What our account should have, in millionths of a STRK. Releases are what costs: about 180 million L2 gas each.
const ENOUGH: u64 = 20_000_000;
/// The most that one of our transactions may cost, in fri. While the network asks more, we wait. A release costs less
/// than a STRK at usual prices.
const MAX_FEE: u128 = 10_000_000_000_000_000_000;
/// Events in one answer.
const PAGE: u32 = 500;

pub struct Starknet {
    rpc: Rpc,
    route: Route,
    vault: Felt,
    coin: Felt,
    start: u64,
    /// Secret and address of our account. Who only reads has none.
    account: Option<(Felt, Felt)>,
}

#[derive(Deserialize)]
struct Receipt {
    execution_status: String,
    finality_status: String,
    /// Missing while the block is open. Older servers call the transaction accepted by then.
    block_hash: Option<Felt>,
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    from_address: Felt,
    keys: Vec<Felt>,
    data: Vec<Felt>,
    #[serde(default)]
    transaction_hash: Felt,
}

#[derive(Deserialize)]
struct Events {
    events: Vec<Event>,
    continuation_token: Option<String>,
}

#[derive(Deserialize)]
struct Block {
    block_number: u64,
    timestamp: u64,
}

#[derive(Deserialize)]
struct Status {
    finality_status: String,
    execution_status: Option<String>,
}

#[derive(Deserialize)]
struct Estimate {
    l1_gas_consumed: Felt,
    l1_gas_price: Felt,
    l2_gas_consumed: Felt,
    l2_gas_price: Felt,
    l1_data_gas_consumed: Felt,
    l1_data_gas_price: Felt,
}

impl Starknet {
    pub fn new(url: &str, route: Route, start: u64, key: Option<[u8; 32]>) -> Result<Self> {
        let vault = felt(&route.vault)?;
        let coin = Word::try_from(route.coin.as_slice())
            .map_err(|_| Error::Refused("the coin is not an address".to_owned()))
            .and_then(|coin| felt(&coin))?;
        let account = key.map(|key| {
            let key = felt(&key)?;
            Ok::<_, Error>((key, tx::account_address(get_public_key(&key))))
        });
        Ok(Self {
            rpc: Rpc::new(url)?,
            route,
            vault,
            coin,
            start,
            account: account.transpose()?,
        })
    }

    fn key(&self) -> Result<(Felt, Felt)> {
        self.account
            .ok_or_else(|| Error::Refused("no key for an account".to_owned()))
    }

    /// Calls a view in the newest block that counts.
    async fn view(&self, contract: Felt, function: &str, calldata: &[Felt]) -> Result<Vec<Felt>> {
        let block = if WANTED == "ACCEPTED_ON_L2" {
            "latest"
        } else {
            "l1_accepted"
        };
        self.rpc
            .call(contract, selector(function), calldata, json!(block))
            .await
    }

    async fn block(&self, id: &str) -> Result<Block> {
        let params = json!({ "block_id": id });
        self.rpc.get("starknet_getBlockWithTxHashes", params).await
    }

    async fn units_of(&self, owner: Felt) -> Result<u64> {
        units(self.balance(owner).await? / UNIT)
    }

    /// The deposit that an event of the vault records.
    fn read_deposit(&self, event: &Event, tx: Felt) -> Result<Option<Deposit>> {
        let (vault, name) = (self.vault, selector("Deposit"));
        match (event.keys.as_slice(), event.data.as_slice()) {
            ([kind, number, high, commit, commit_high], [amount])
                if event.from_address == vault && *kind == name =>
            {
                Ok(Some(Deposit {
                    id: join(*number, *high),
                    commit: join(*commit, *commit_high),
                    units: units(u128_of(*amount)?)?,
                    tx: show(tx),
                }))
            }
            _ => Ok(None),
        }
    }

    async fn nonce(&self, account: Felt) -> Result<Felt> {
        let params = json!({ "block_id": "latest", "contract_address": account });
        self.rpc.get("starknet_getNonce", params).await
    }

    /// Fees for `calldata` from an estimate, with room for prices that rise until it is in a block.
    async fn bounds(&self, key: &Felt, mut invoke: Invoke, chain: Felt) -> Result<Bounds> {
        invoke.version = ESTIMATE;
        invoke.sign(key, chain)?;
        let params = json!({ "request": [invoke], "simulation_flags": [], "block_id": "latest" });
        let answer = self.rpc.request("starknet_estimateFee", params).await??;
        let [estimate]: [Estimate; 1] = parse(answer)?;
        let bound = |amount: Felt, price: Felt| {
            Ok::<_, Error>(Bound {
                max_amount: margin(u128_of(amount)?).into(),
                max_price_per_unit: margin(u128_of(price)?).into(),
            })
        };
        let bounds = Bounds {
            l1_gas: bound(estimate.l1_gas_consumed, estimate.l1_gas_price)?,
            l2_gas: bound(estimate.l2_gas_consumed, estimate.l2_gas_price)?,
            l1_data_gas: bound(estimate.l1_data_gas_consumed, estimate.l1_data_gas_price)?,
        };
        let most = bounds.most()?;
        if most > MAX_FEE {
            return Err(Error::Unreachable(format!(
                "the transaction may cost {most} fri now"
            )));
        }
        Ok(bounds)
    }

    /// Coins of an account, in fri.
    async fn balance(&self, account: Felt) -> Result<u128> {
        fri(&self.view(self.coin, "balance_of", &[account]).await?)
    }

    /// Function and arguments of a call, with a quorum of each group picked from its signatures.
    async fn arguments(&self, call: &Call) -> Result<(&'static str, Vec<Felt>)> {
        let now = self.guardians().await?;
        let (route, set, current) = (&self.route, now.set, &now.groups);
        let hash = |groups: &Groups| {
            let hash = groups.hash();
            hash.ok_or_else(|| Error::Refused("groups that no vault takes".to_owned()))
        };
        Ok(match call {
            Call::Sweep {
                commit,
                expiry,
                signatures,
                ..
            } => {
                let digest = route.sweep(*commit, set, *expiry).digest();
                let mut arguments = Vec::from(split(commit));
                arguments.push((*expiry).into());
                arguments.extend(both(current, &digest, signatures)?);
                ("sweep", arguments)
            }
            Call::Release {
                release,
                signatures,
            } => {
                let digest = route.release(release, set).digest();
                let mut arguments = Vec::from(split(&release.id));
                arguments.push(felt(&release.recipient)?);
                arguments.push(release.units.into());
                arguments.extend(both(current, &digest, signatures)?);
                ("release", arguments)
            }
            Call::Propose {
                groups,
                expiry,
                signatures,
            } => {
                let digest = route.propose(hash(groups)?, set, *expiry).digest();
                let mut arguments = write_groups(groups);
                arguments.push((*expiry).into());
                arguments.extend(both(current, &digest, signatures)?);
                ("propose", arguments)
            }
            Call::Accept { expiry, signatures } => {
                let pending = self.keys().await?.pending;
                let next =
                    pending.ok_or_else(|| Error::Refused("no groups are pending".to_owned()))?;
                let digest = route.accept(hash(&next.groups)?, set, *expiry).digest();
                let mut arguments = vec![Felt::from(*expiry)];
                arguments.extend(both(&next.groups, &digest, signatures)?);
                ("accept", arguments)
            }
            Call::Recover {
                groups,
                expiry,
                signatures,
            } => {
                let digest = route.recover(hash(groups)?, set, *expiry).digest();
                let mut arguments = write_groups(groups);
                arguments.push((*expiry).into());
                arguments.extend(signers(&current.recovery, &digest, signatures)?);
                ("recover", arguments)
            }
        })
    }

    /// What these views of the vault answer, all in the same block.
    async fn views<const N: usize>(&self, views: [&str; N]) -> Result<[Vec<Felt>; N]> {
        let block = self.block("latest").await?.block_number;
        let mut answers = Vec::with_capacity(N);
        for view in views {
            let block = json!({ "block_number": block });
            let answer = self.rpc.call(self.vault, selector(view), &[], block);
            answers.push(answer.await?);
        }
        answers
            .try_into()
            .map_err(|_| Error::Unreachable("answers are missing".to_owned()))
    }

    /// What became of a transaction, or `None` if the server does not have it.
    async fn status(&self, hash: &str) -> Result<Option<Fate>> {
        let params = json!({ "transaction_hash": hash });
        let answer = self
            .rpc
            .request("starknet_getTransactionStatus", params)
            .await?;
        let status: Status = match answer {
            Ok(value) => parse(value)?,
            Err(fault) if fault.is_unknown_transaction() => return Ok(None),
            Err(fault) => return Err(fault.into()),
        };
        Ok(Some(match status.finality_status.as_str() {
            "REJECTED" => Fate::Dead,
            finality if is_final(finality) => {
                if status.execution_status.as_deref() == Some("SUCCEEDED") {
                    Fate::Applied
                } else {
                    Fate::Failed
                }
            }
            _ => Fate::Open,
        }))
    }
}

#[async_trait]
impl Vault for Starknet {
    fn route(&self) -> &Route {
        &self.route
    }

    async fn network(&self) -> Result<Word> {
        // Deposit addresses are computed here, so a vault that would compute others must not be used.
        let settings = self.view(self.vault, "settings", &[]).await?;
        if settings.get(..2) != Some(&[self.coin, DEPOSIT_CLASS]) {
            return Err(Error::Refused(
                "the vault has another coin, or another class at its deposit addresses".to_owned(),
            ));
        }
        let chain: Felt = self.rpc.get("starknet_chainId", json!([])).await?;
        Ok(chain.to_bytes_be())
    }

    fn parse_address(&self, text: &str) -> Option<Word> {
        let digits = text.strip_prefix("0x")?;
        if digits.is_empty() || digits.len() > 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let mut word = [0; 32];
        hex::decode_to_slice(format!("{digits:0>64}"), &mut word).ok()?;
        // Mixed case is a checksum.
        let lower = digits.bytes().any(|b| b.is_ascii_lowercase());
        let upper = digits.bytes().any(|b| b.is_ascii_uppercase());
        if lower && upper && !checksum(&word).ends_with(digits) {
            return None;
        }
        // Zero and everything from 2^251 are no contracts.
        (word != [0; 32] && word[0] < 0x08).then_some(word)
    }

    fn show_address(&self, address: &Word) -> String {
        format!("0x{}", hex::encode(address))
    }

    fn deposit_address(&self, commit: &Word) -> Word {
        let [low, high] = split(commit);
        let calldata = [self.coin, high, low];
        contract_address(self.vault, Felt::ZERO, DEPOSIT_CLASS, &calldata).to_bytes_be()
    }

    fn refund(&self, inner: &Word, refund: &Word) -> Value {
        let calldata: Vec<_> = [inner, refund].into_iter().flat_map(split).collect();
        json!({ "contractAddress": self.vault, "entrypoint": "refund", "calldata": calldata })
    }

    async fn guardians(&self) -> Result<Guardians> {
        let [groups, set] = self.views(["guardians", "guardian_set"]).await?;
        guardians_of(groups, &set)
    }

    async fn keys(&self) -> Result<Keys> {
        let views = ["guardians", "guardian_set", "pending", "active", "settings"];
        let [groups, set, pending, active, settings] = self.views(views).await?;
        // The two are the last of the settings.
        let Some((_, [quiet, delay])) = settings.split_last_chunk::<2>() else {
            return Err(Error::Unreachable("bad settings".to_owned()));
        };
        Ok(Keys {
            guardians: guardians_of(groups, &set)?,
            pending: pending_of(pending)?,
            active: single(&active)?,
            quiet: units(u128_of(*quiet)?)?,
            delay: units(u128_of(*delay)?)?,
        })
    }

    async fn deposit(&self, id: &Word, tx: &str) -> Result<Option<Deposit>> {
        let Ok(hash) = Felt::from_hex(tx) else {
            return Ok(None);
        };
        let params = json!({ "transaction_hash": hash });
        let answer = self
            .rpc
            .request("starknet_getTransactionReceipt", params)
            .await?;
        let receipt: Receipt = match answer {
            Ok(value) => parse(value)?,
            Err(fault) if fault.is_unknown_transaction() => return Ok(None),
            Err(fault) => return Err(fault.into()),
        };
        if receipt.execution_status != "SUCCEEDED"
            || !is_final(&receipt.finality_status)
            || receipt.block_hash.is_none()
        {
            return Ok(None);
        }
        for event in &receipt.events {
            if let Some(deposit) = self.read_deposit(event, hash)?
                && deposit.id == *id
            {
                return Ok(Some(deposit));
            }
        }
        Ok(None)
    }

    async fn released(&self, id: &Word) -> Result<bool> {
        let answer = self.view(self.vault, "is_released", &split(id)).await?;
        Ok(answer.first() == Some(&Felt::ONE))
    }

    async fn held(&self) -> Result<u64> {
        self.units_of(self.vault).await
    }

    async fn tip(&self) -> Result<(u64, u64)> {
        let block = self.block("latest").await?;
        Ok((block.block_number, block.timestamp))
    }

    async fn waiting(&self, commits: &[Word]) -> Result<Vec<u64>> {
        let mut calldata = vec![Felt::from(commits.len())];
        calldata.extend(commits.iter().flat_map(split));
        let answer = self.view(self.vault, "waiting", &calldata).await?;
        match answer.split_first() {
            Some((_, amounts)) if amounts.len() == commits.len() => {
                amounts.iter().map(|a| units(u128_of(*a)?)).collect()
            }
            _ => Err(Error::Unreachable("bad list of amounts".to_owned())),
        }
    }

    async fn deposits(
        &self,
        _known: &[(Word, u32)],
        cursor: Option<&str>,
    ) -> Result<(Vec<Deposit>, String)> {
        let from = match cursor {
            Some(cursor) => cursor
                .parse()
                .map_err(|_| Error::Refused(format!("bad cursor {cursor}")))?,
            None => self.start,
        };
        let id = if WANTED == "ACCEPTED_ON_L2" {
            "latest"
        } else {
            "l1_accepted"
        };
        let to = self.block(id).await?.block_number;
        if from > to {
            return Ok((Vec::new(), from.to_string()));
        }

        let mut deposits = Vec::new();
        let mut token = None;
        loop {
            let mut filter = json!({
                "from_block": { "block_number": from },
                "to_block": { "block_number": to },
                "address": self.vault,
                "keys": [[selector("Deposit")]],
                "chunk_size": PAGE,
            });
            if let Some(token) = token {
                filter["continuation_token"] = Value::String(token);
            }
            let params = json!({ "filter": filter });
            let page: Events = self.rpc.get("starknet_getEvents", params).await?;
            for event in &page.events {
                deposits.extend(self.read_deposit(event, event.transaction_hash)?);
            }
            token = page.continuation_token;
            if token.is_none() {
                return Ok((deposits, (to + 1).to_string()));
            }
        }
    }
}

#[async_trait]
impl Courier for Starknet {
    fn account(&self) -> String {
        self.account
            .map(|(_, address)| show(address))
            .unwrap_or_default()
    }

    async fn funds(&self) -> Result<(u64, u64)> {
        let (_, account) = self.key()?;
        Ok((units(self.balance(account).await? / MILLIONTH)?, ENOUGH))
    }

    async fn prepare(&self, call: &Call) -> Result<Prepared> {
        let (key, account) = self.key()?;
        let (function, arguments) = self.arguments(call).await?;
        let calldata = execute(self.vault, function, &arguments);
        let chain = Felt::from_bytes_be(&self.route.network);
        let nonce = self.nonce(account).await.map_err(|error| match error {
            Error::Refused(_) => {
                Error::Refused(format!("our account {} does not exist yet", show(account)))
            }
            other => other,
        })?;
        let mut invoke = Invoke::new(INVOKE, account, calldata, nonce);
        invoke.resource_bounds = self.bounds(&key, invoke.clone(), chain).await?;
        // The network takes no transaction that its sender could not pay for. That is no failure of the call, so it is not
        // even made before the account has the coins.
        let (has, most) = (self.balance(account).await?, invoke.resource_bounds.most()?);
        if has < most {
            return Err(Error::Unreachable(format!(
                "our account has {has} fri and the transaction may cost {most}"
            )));
        }
        let hash = invoke.sign(&key, chain)?;
        let envelope = serde_json::to_vec(&invoke)
            .map_err(|e| Error::Refused(format!("cannot write the transaction: {e}")))?;
        Ok(Prepared {
            tx: show(hash),
            envelope,
        })
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        if let Some(fate) = self.status(&tx.tx).await? {
            return Ok(fate);
        }
        let invoke: Invoke = serde_json::from_slice(&tx.envelope)
            .map_err(|e| Error::Refused(format!("not a transaction of ours: {e}")))?;
        let used = self.nonce(invoke.sender_address).await?;
        if used.to_bytes_be() > invoke.nonce.to_bytes_be() {
            // It may have been this one, since the status was asked.
            return Ok(self.status(&tx.tx).await?.unwrap_or(Fate::Dead));
        }
        let params = json!({ "invoke_transaction": invoke });
        let answer = self
            .rpc
            .request("starknet_addInvokeTransaction", params)
            .await?;
        Ok(match answer {
            // Nobody has it, and nobody takes it at this price. Another one with the same nonce can replace it: only one
            // of them can ever count.
            Err(fault) if fault.is_too_cheap() => Fate::Dead,
            // The same, but a new one at once would hardly do better.
            Err(fault) if fault.is_rejected() => Fate::Failed,
            // Whatever else the server says to these bytes now, also that it has them already, it stays open until the
            // nonce is used.
            _ => Fate::Open,
        })
    }
}

fn is_final(finality: &str) -> bool {
    finality == WANTED || finality == "ACCEPTED_ON_L1"
}

/// A word as one felt. Larger ones are no felt.
fn felt(word: &Word) -> Result<Felt> {
    let felt = Felt::from_bytes_be(word);
    if felt.to_bytes_be() != *word {
        return Err(Error::Refused("too large for Starknet".to_owned()));
    }
    Ok(felt)
}

/// Low and high half of a `u256`, the way Cairo takes it.
fn split(word: &Word) -> [Felt; 2] {
    let (high, low) = word.split_at(16);
    [low, high].map(Felt::from_bytes_be_slice)
}

fn join(low: Felt, high: Felt) -> Word {
    let mut word = [0; 32];
    word[..16].copy_from_slice(&high.to_bytes_be()[16..]);
    word[16..].copy_from_slice(&low.to_bytes_be()[16..]);
    word
}

fn u128_of(felt: Felt) -> Result<u128> {
    u128::try_from(felt).map_err(|_| Error::Unreachable("number too large".to_owned()))
}

fn units(amount: u128) -> Result<u64> {
    u64::try_from(amount).map_err(|_| Error::Unreachable("amount too large".to_owned()))
}

/// A balance, which is a `u256` of which fri use the low half.
fn fri(balance: &[Felt]) -> Result<u128> {
    match balance {
        [low, high] if *high == Felt::ZERO => u128_of(*low),
        _ => Err(Error::Unreachable("bad balance".to_owned())),
    }
}

fn margin(estimate: u128) -> u128 {
    estimate.saturating_add(estimate / 2)
}

/// A hash or an address as explorers write it.
fn show(felt: Felt) -> String {
    format!("0x{}", hex::encode(felt.to_bytes_be()))
}

/// The address with capital letters where the Keccak-256 of the number has a high bit.
fn checksum(address: &Word) -> String {
    let first = address.iter().position(|b| *b != 0).unwrap_or(31);
    let hash = Keccak256::digest(&address[first..]);
    let chars = hex::encode(address).into_bytes();
    let cased = chars.into_iter().enumerate().map(|(i, c)| {
        let nibble = if i % 2 == 0 {
            hash[i / 2] >> 4
        } else {
            hash[i / 2] & 0x0f
        };
        if nibble >= 8 {
            char::from(c.to_ascii_uppercase())
        } else {
            char::from(c)
        }
    });
    cased.collect()
}

/// The signatures of operators and co-signers, as every call takes them.
fn both(groups: &Groups, digest: &Word, signatures: &[Signature]) -> Result<Vec<Felt>> {
    let mut out = signers(&groups.operators, digest, signatures)?;
    out.extend(signers(&groups.cosigners, digest, signatures)?);
    Ok(out)
}

/// What one group brings: a bitmap of who signed, and the signatures in that order.
fn signers(group: &Group, digest: &Word, signatures: &[Signature]) -> Result<Vec<Felt>> {
    let picked = group.pick(digest, signatures)?;
    // A vault has at most 32 names in a group.
    let bitmap = picked
        .iter()
        .try_fold(0, |bits, (place, _)| {
            Some(bits | 1u32.checked_shl(u32::try_from(*place).ok()?)?)
        })
        .ok_or_else(|| Error::Refused("a group is too large".to_owned()))?;
    let mut out = vec![bitmap.into(), picked.len().into()];
    out.extend(picked.iter().flat_map(|(_, s)| serialize(s)));
    Ok(out)
}

/// Each group as its names and its quorum.
fn write_groups(groups: &Groups) -> Vec<Felt> {
    let mut out = Vec::new();
    for group in [&groups.operators, &groups.cosigners, &groups.recovery] {
        out.push(group.names.len().into());
        out.extend(group.names.iter().map(|n| Felt::from_bytes_be_slice(n)));
        out.push(group.quorum.into());
    }
    out
}

fn read_groups(answer: &mut impl Iterator<Item = Felt>) -> Result<Groups> {
    let mut group = || {
        let size = u128_of(answer.next()?).ok()?;
        let names = (0..size)
            .map(|_| {
                let mut name = [0; 20];
                name.copy_from_slice(&answer.next()?.to_bytes_be()[12..]);
                Some(name)
            })
            .collect::<Option<Vec<Guardian>>>()?;
        let quorum = u8::try_from(u128_of(answer.next()?).ok()?).ok()?;
        Some(Group { names, quorum })
    };
    let mut groups = || {
        Some(Groups {
            operators: group()?,
            cosigners: group()?,
            recovery: group()?,
        })
    };
    groups().ok_or_else(|| Error::Unreachable("bad list of guardians".to_owned()))
}

fn guardians_of(groups: Vec<Felt>, set: &[Felt]) -> Result<Guardians> {
    Ok(Guardians {
        groups: read_groups(&mut groups.into_iter())?,
        set: u32::try_from(single(set)?)
            .map_err(|_| Error::Unreachable("bad set number".to_owned()))?,
    })
}

/// An `Option`, which has a zero in front if there is something.
fn pending_of(answer: Vec<Felt>) -> Result<Option<Pending>> {
    let odd = || Error::Unreachable("bad pending guardians".to_owned());
    let mut answer = answer.into_iter();
    let kind = answer.next().ok_or_else(odd)?;
    if kind == Felt::ONE {
        return Ok(None);
    }
    if kind != Felt::ZERO {
        return Err(odd());
    }
    let groups = read_groups(&mut answer)?;
    let rest: Vec<_> = answer.collect();
    let [since, recovery] = rest.as_slice() else {
        return Err(odd());
    };
    Ok(Some(Pending {
        groups,
        since: units(u128_of(*since)?)?,
        recovery: *recovery != Felt::ZERO,
    }))
}

/// An answer that is one number.
fn single(answer: &[Felt]) -> Result<u64> {
    match answer {
        [number] => units(u128_of(*number)?),
        _ => Err(Error::Unreachable("bad number".to_owned())),
    }
}

/// `r`, `s` and `v` as the vault reads them.
fn serialize(signature: &Signature) -> [Felt; 5] {
    let half = |range| Felt::from_bytes_be_slice(&signature[range]);
    [
        half(16..32),
        half(0..16),
        half(48..64),
        half(32..48),
        signature[64].into(),
    ]
}

#[cfg(test)]
mod tests {
    //! The answers are those of starknet.js.

    use super::*;

    fn word(hex_digits: &str) -> Word {
        let mut word = [0; 32];
        hex::decode_to_slice(format!("{hex_digits:0>64}"), &mut word)
            .unwrap_or_else(|e| panic!("{e}"));
        word
    }

    fn vault() -> Starknet {
        let route = Route {
            stellar: [1; 32],
            gateway: [2; 32],
            network: word("534e5f5345504f4c4941"),
            vault: word("02c0ffee"),
            coin: word("04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d").to_vec(),
        };
        Starknet::new("http://localhost:1", route, 0, None).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn the_deposit_address_of_a_commit() {
        let commit = word("f000000000000000000000000000000100000000000000000000000000000002");
        assert_eq!(
            vault().deposit_address(&commit),
            word("073f96041bf8bd0278de623d2b5638396df4f130591be34844805a4571ad5dba")
        );
    }

    #[test]
    fn addresses_as_people_write_them() {
        let vault = vault();
        let strk = word("04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d");
        let checked = "0x04718f5a0Fc34cC1AF16A1cdee98fFB20C31f5cD61D6Ab07201858f4287c938D";
        assert_eq!(vault.parse_address(checked), Some(strk));
        assert_eq!(vault.parse_address(&vault.show_address(&strk)), Some(strk));
        assert_eq!(
            vault.parse_address(
                "0x0000000000000000000000000000000000000000000000000123456789aBCdeF"
            ),
            Some(word("0123456789abcdef"))
        );
        // One letter in the wrong case.
        assert_eq!(
            vault.parse_address(&checked.replace("f5a0F", "f5a0f")),
            None
        );
        for wrong in [
            "",
            "0x",
            "0x0",
            "4718",
            "0x8000000000000000000000000000000000000000000000000000000000000000",
            "0xg",
        ] {
            assert_eq!(vault.parse_address(wrong), None, "{wrong}");
        }
    }
}
