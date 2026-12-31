//! The vault on Solana, over JSON-RPC. The program is in `vaults/solana`, and its README has the accounts.

mod message;
mod rpc;

use std::collections::BTreeMap;

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::{Value, json};

use crate::vault::{
    Call, Courier, Deposit, Error, Fate, Guardian, Guardians, Prepared, Release, Result, Route,
    Signature, Vault, signer,
};
use message::{Account, Instruction, derive};
use rpc::{Rpc, number};

type Key = [u8; 32];

/// The program of `vaults/solana/program-id.txt`. An address depends on it, so it has to be known without asking.
const PROGRAM: &str = "Dft9afB6SAwRsXtWNzkZfA6WyTUH5EZjGxDrQF2jfTjv";
const COMPUTE_BUDGET: &str = "ComputeBudget111111111111111111111111111111";
const SYSTEM: Key = [0; 32];
/// Owners of the accounts that the runtime keeps for itself. Nothing can be paid to them.
const RUNTIME: [&str; 2] = [
    "NativeLoader1111111111111111111111111111111",
    "Sysvar1111111111111111111111111111111111111",
];

const LAMPORTS_PER_UNIT: u64 = 100;
/// In millionths of a SOL. A sweep costs about 1 400 of them and a release 900, mostly the rent of what they make.
const ENOUGH_FUNDS: u64 = 200_000;
const SWEEP_COMPUTE: u32 = 60_000;
/// Seven signatures to recover are 175 000 of them.
const RELEASE_COMPUTE: u32 = 400_000;
/// In millionths of a lamport for each compute unit.
const COMPUTE_PRICE: u64 = 10_000;
/// Most accounts that one `getMultipleAccounts` takes.
const BATCH: usize = 100;
/// Most entries in an answer to `getSignaturesForAddress`.
const SIGNATURES: usize = 1_000;

const VAULT_TAG: u8 = 1;
const RECORD_TAG: u8 = 2;
/// The header of a vault account, before its settings.
const VAULT_HEADER: usize = 17;

pub struct Solana {
    rpc: Rpc,
    route: Route,
    program: Key,
    key: Option<SigningKey>,
}

impl Solana {
    /// `start` is not needed: every record is found by its address.
    pub fn new(url: &str, route: Route, start: u64, key: Option<[u8; 32]>) -> Result<Self> {
        let _ = start;
        Ok(Self {
            rpc: Rpc::new(url)?,
            route,
            program: key32(PROGRAM)?,
            key: key.map(|key| SigningKey::from_bytes(&key)),
        })
    }

    fn pda(&self, seeds: &[&[u8]]) -> Key {
        derive(seeds, &self.program)
    }

    fn record(&self, commit: &Key, number: u32) -> Key {
        let number = number.to_le_bytes();
        self.pda(&[b"record", &self.route.vault, commit, &number])
    }

    fn mark(&self, id: &Key) -> Key {
        self.pda(&[b"paid", &self.route.vault, id])
    }

    /// Accounts of the program that exist, `None` for the others.
    async fn accounts(&self, keys: &[Key], commitment: &str) -> Result<Vec<Option<rpc::Account>>> {
        let mut found = Vec::with_capacity(keys.len());
        for keys in keys.chunks(BATCH) {
            found.extend(self.rpc.accounts(keys, commitment).await?);
        }
        Ok(found)
    }

    /// Commit and units, if this is a record of our vault.
    fn read_record(&self, account: &rpc::Account) -> Option<(Key, u64)> {
        let data: &[u8; 73] = account.data.as_slice().try_into().ok()?;
        let ours = account.owner == self.program
            && data[0] == RECORD_TAG
            && data[1..33] == self.route.vault;
        let commit = data[33..65].try_into().ok()?;
        let units = u64::from_le_bytes(data[65..].try_into().ok()?);
        ours.then_some((commit, units))
    }

    /// The vault account, which only the program can have made.
    async fn vault(&self, commitment: &str) -> Result<rpc::Account> {
        let account = self.rpc.account(&self.route.vault, commitment).await?;
        account
            .filter(|a| {
                a.owner == self.program
                    && a.data.first() == Some(&VAULT_TAG)
                    && a.data.len() > VAULT_HEADER
            })
            .ok_or_else(|| Error::Refused("there is no vault at this address".into()))
    }

    /// The transaction that made a record: the oldest one that names it and did not fail. Empty if one answer cannot
    /// hold them all. Anybody can name the record in transactions of their own, and the deposit counts without this.
    async fn made_by(&self, record: &Key) -> Result<String> {
        let params = json!([bs58::encode(record).into_string(), { "commitment": "finalized" }]);
        let list = self.rpc.call("getSignaturesForAddress", params).await?;
        let oldest = list
            .as_array()
            .filter(|list| list.len() < SIGNATURES)
            .and_then(|list| list.iter().rev().find(|entry| entry["err"].is_null()))
            .and_then(|entry| entry["signature"].as_str());
        Ok(oldest.unwrap_or_default().to_owned())
    }

    fn payer(&self) -> Result<&SigningKey> {
        self.key
            .as_ref()
            .ok_or_else(|| Error::Refused("no key to pay with".into()))
    }

    /// The first number at or after `known` that no deposit of the commit has.
    async fn free_number(&self, commit: &Key, known: u32) -> Result<u32> {
        let mut number = known;
        while self
            .rpc
            .account(&self.record(commit, number), "confirmed")
            .await?
            .is_some_and(|account| self.read_record(&account).is_some())
        {
            number = number
                .checked_add(1)
                .ok_or_else(|| Error::Refused("no number is left".into()))?;
        }
        Ok(number)
    }

    async fn sweep(&self, payer: Key, commit: &Key, known: u32) -> Result<Instruction> {
        let number = self.free_number(commit, known).await?;
        let mut accounts = vec![
            Account::signer(payer),
            Account::writable(self.route.vault),
            Account::writable(self.deposit_address(commit)),
            Account::writable(self.record(commit, number)),
            Account::readonly(SYSTEM),
        ];
        if let Some(previous) = number.checked_sub(1) {
            accounts.push(Account::readonly(self.record(commit, previous)));
        }
        Ok(Instruction {
            program: self.program,
            accounts,
            data: [&[1][..], commit, &number.to_le_bytes()].concat(),
        })
    }

    async fn release_call(
        &self,
        payer: Key,
        release: &Release,
        signatures: &[Signature],
    ) -> Result<Instruction> {
        let guardians = self.guardians().await?;
        let digest = self.route.release(release).digest();
        let (operators, mut chosen) = pick(
            &digest,
            signatures,
            &guardians.operators,
            guardians.operator_quorum,
        )?;
        let (cosigners, more) = pick(
            &digest,
            signatures,
            &guardians.cosigners,
            guardians.cosigner_quorum,
        )?;
        chosen.extend(more);
        let mut data = vec![2];
        data.extend(release.id);
        data.extend(release.recipient);
        data.extend(release.units.to_le_bytes());
        data.extend(operators.to_le_bytes());
        data.extend(cosigners.to_le_bytes());
        data.extend(chosen.concat());
        Ok(Instruction {
            program: self.program,
            accounts: vec![
                Account::signer(payer),
                Account::writable(self.route.vault),
                Account::writable(release.recipient),
                Account::writable(self.mark(&release.id)),
                Account::readonly(SYSTEM),
            ],
            data,
        })
    }
}

/// The bitmap and the signatures of the first `quorum` guardians of a group that signed, in the order of the group.
fn pick(
    digest: &Key,
    signatures: &[Signature],
    group: &[Guardian],
    quorum: usize,
) -> Result<(u16, Vec<Signature>)> {
    let signed: BTreeMap<usize, Signature> = signatures
        .iter()
        .filter_map(|signature| {
            let name = signer(digest, signature)?;
            let place = group.iter().position(|g| *g == name)?;
            Some((place, *signature))
        })
        .collect();
    if signed.len() < quorum {
        return Err(Error::Refused(format!(
            "{} of {quorum} signatures of a group",
            signed.len()
        )));
    }
    let (places, chosen): (Vec<_>, Vec<_>) = signed.into_iter().take(quorum).unzip();
    let bitmap = places.iter().fold(0, |bits, place| bits | 1 << place);
    Ok((bitmap, chosen))
}

fn key32(text: &str) -> Result<Key> {
    let mut key = [0; 32];
    match bs58::decode(text).onto(&mut key) {
        Ok(32) => Ok(key),
        _ => Err(Error::Unreachable(format!("not an address: {text}"))),
    }
}

/// What the program said no with.
fn name_of(error: &Value) -> String {
    let code = error["InstructionError"][1]["Custom"].as_u64();
    let name = match code {
        Some(1) => "bad settings",
        Some(2) => "wrong account",
        Some(3) => "less than the minimum",
        Some(4) => "done before",
        Some(5) => "not the quorum",
        Some(6) => "bad signature",
        Some(7) => "too fast for the bucket",
        Some(8) => "the vault does not hold that much",
        Some(9) => "a number was left out",
        _ => return error.to_string(),
    };
    name.into()
}

#[async_trait]
impl Vault for Solana {
    fn route(&self) -> &Route {
        &self.route
    }

    async fn network(&self) -> Result<Key> {
        let hash = self.rpc.call("getGenesisHash", json!([])).await?;
        key32(hash.as_str().unwrap_or_default())
    }

    fn parse_address(&self, text: &str) -> Option<Key> {
        key32(text).ok()
    }

    fn show_address(&self, address: &Key) -> String {
        bs58::encode(address).into_string()
    }

    fn deposit_address(&self, commit: &Key) -> Key {
        self.pda(&[b"deposit", &self.route.vault, commit])
    }

    async fn accepts(&self, recipient: &Key) -> Result<bool> {
        let Some(account) = self.rpc.account(recipient, "confirmed").await? else {
            return Ok(true);
        };
        let mut runtime = false;
        for owner in RUNTIME {
            runtime |= account.owner == key32(owner)?;
        }
        Ok(!account.executable && !runtime)
    }

    async fn guardians(&self) -> Result<Guardians> {
        let data = self.vault("finalized").await?.data;
        settings_guardians(&data[VAULT_HEADER..])
            .ok_or_else(|| Error::Unreachable("settings that make no sense".into()))
    }

    async fn deposit(&self, id: &Key, tx: &str) -> Result<Option<Deposit>> {
        let account = self.rpc.account(id, "finalized").await?;
        let record = account.and_then(|account| self.read_record(&account));
        Ok(record.map(|(commit, units)| Deposit {
            id: *id,
            commit,
            units,
            tx: tx.to_owned(),
        }))
    }

    async fn released(&self, id: &Key) -> Result<bool> {
        let mark = self.rpc.account(&self.mark(id), "finalized").await?;
        Ok(mark.is_some_and(|mark| mark.owner == self.program))
    }

    async fn held(&self) -> Result<u64> {
        let vault = self.vault("finalized").await?;
        let params = json!([vault.data.len()]);
        let rent = self
            .rpc
            .call("getMinimumBalanceForRentExemption", params)
            .await?;
        Ok(vault.lamports.saturating_sub(number(&rent)?) / LAMPORTS_PER_UNIT)
    }

    async fn tip(&self) -> Result<(u64, u64)> {
        let params = json!([{ "commitment": "finalized" }]);
        let slot = number(&self.rpc.call("getSlot", params).await?)?;
        let time = self.rpc.call("getBlockTime", json!([slot])).await?;
        Ok((slot, number(&time)?))
    }

    async fn waiting(&self, commits: &[Key]) -> Result<Vec<u64>> {
        let addresses: Vec<_> = commits.iter().map(|c| self.deposit_address(c)).collect();
        let accounts = self.accounts(&addresses, "confirmed").await?;
        Ok(accounts
            .into_iter()
            .map(|a| a.map_or(0, |a| a.lamports / LAMPORTS_PER_UNIT))
            .collect())
    }

    async fn deposits(
        &self,
        known: &[(Key, u32)],
        _cursor: Option<&str>,
    ) -> Result<(Vec<Deposit>, String)> {
        let mut deposits = Vec::new();
        let mut next = known.to_vec();
        // One round for each deposit that the caller has not seen yet.
        while !next.is_empty() {
            let records: Vec<_> = next.iter().map(|(c, n)| self.record(c, *n)).collect();
            let accounts = self.accounts(&records, "finalized").await?;
            let mut more = Vec::new();
            for (((commit, number), record), account) in next.into_iter().zip(records).zip(accounts)
            {
                let Some((_, units)) = account.and_then(|a| self.read_record(&a)) else {
                    continue;
                };
                deposits.push(Deposit {
                    id: record,
                    commit,
                    units,
                    tx: self.made_by(&record).await?,
                });
                more.extend(number.checked_add(1).map(|number| (commit, number)));
            }
            next = more;
        }
        Ok((deposits, String::new()))
    }
}

/// The names and quorums in the settings of a vault.
fn settings_guardians(settings: &[u8]) -> Option<Guardians> {
    // Network, Stellar network, gateway and four numbers come first.
    let (&[operator_quorum, cosigner_quorum, operators, cosigners], names) =
        settings.get(128..)?.split_first_chunk::<4>()?;
    let (names, rest) = names.as_chunks::<20>();
    let (operators, more) = names.split_at_checked(operators.into())?;
    (rest.is_empty() && more.len() == usize::from(cosigners)).then(|| Guardians {
        operators: operators.to_vec(),
        operator_quorum: operator_quorum.into(),
        cosigners: more.to_vec(),
        cosigner_quorum: cosigner_quorum.into(),
    })
}

#[async_trait]
impl Courier for Solana {
    fn account(&self) -> String {
        self.key.as_ref().map_or_else(String::new, |key| {
            bs58::encode(key.verifying_key().as_bytes()).into_string()
        })
    }

    async fn funds(&self) -> Result<(u64, u64)> {
        let params = json!([self.account(), { "commitment": "confirmed" }]);
        let balance = self.rpc.call("getBalance", params).await?;
        // A millionth of a SOL is 1 000 lamports.
        Ok((number(&balance["value"])? / 1_000, ENOUGH_FUNDS))
    }

    async fn prepare(&self, call: &Call) -> Result<Prepared> {
        let key = self.payer()?;
        let payer = key.verifying_key().to_bytes();
        let (instruction, compute) = match call {
            Call::Sweep { commit, known } => {
                (self.sweep(payer, commit, *known).await?, SWEEP_COMPUTE)
            }
            Call::Release {
                release,
                signatures,
            } => (
                self.release_call(payer, release, signatures).await?,
                RELEASE_COMPUTE,
            ),
        };
        let budget = |data: Vec<u8>| -> Result<Instruction> {
            Ok(Instruction {
                program: key32(COMPUTE_BUDGET)?,
                accounts: Vec::new(),
                data,
            })
        };
        let instructions = [
            budget([&[2][..], &compute.to_le_bytes()].concat())?,
            budget([&[3][..], &COMPUTE_PRICE.to_le_bytes()].concat())?,
            instruction,
        ];

        let params = json!([{ "commitment": "confirmed" }]);
        let latest = self.rpc.call("getLatestBlockhash", params).await?;
        let blockhash = key32(latest["value"]["blockhash"].as_str().unwrap_or_default())?;
        let last_valid = number(&latest["value"]["lastValidBlockHeight"])?;

        let message = message::compile(&payer, &instructions, &blockhash)?;
        let signature = key.sign(&message).to_bytes();
        // One signature, and the message.
        let transaction = [&[1][..], &signature, &message].concat();

        let params = json!([STANDARD.encode(&transaction), {
            "encoding": "base64", "sigVerify": true, "commitment": "confirmed",
        }]);
        let simulated = self.rpc.call("simulateTransaction", params).await?;
        let error = &simulated["value"]["err"];
        if !error.is_null() {
            return Err(Error::Refused(name_of(error)));
        }
        Ok(Prepared {
            tx: bs58::encode(signature).into_string(),
            envelope: [&last_valid.to_le_bytes()[..], &transaction].concat(),
        })
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        let (last_valid, transaction) = tx
            .envelope
            .split_first_chunk::<8>()
            .ok_or_else(|| Error::Refused("not a transaction of this vault".into()))?;
        // The height first: what is not found after the blockhash expired can never be.
        let params = json!([{ "commitment": "finalized" }]);
        let height = number(&self.rpc.call("getBlockHeight", params).await?)?;
        let params = json!([[tx.tx], { "searchTransactionHistory": true }]);
        let statuses = self.rpc.call("getSignatureStatuses", params).await?;
        let status = &statuses["value"][0];
        if status["confirmationStatus"] == "finalized" {
            return Ok(if status["err"].is_null() {
                Fate::Applied
            } else {
                Fate::Failed
            });
        }
        if !status.is_null() {
            return Ok(Fate::Open);
        }
        if height > u64::from_le_bytes(*last_valid) {
            return Ok(Fate::Dead);
        }
        let params = json!([STANDARD.encode(transaction), {
            "encoding": "base64", "skipPreflight": true,
        }]);
        self.rpc.call("sendTransaction", params).await?;
        Ok(Fate::Open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_the_one_of_the_vault() {
        let file = include_str!("../../../vaults/solana/program-id.txt");
        assert_eq!(PROGRAM, file.trim());
    }

    #[test]
    fn derives_addresses_like_solana_does() {
        // From `solana find-program-derived-address`.
        let program = key32(PROGRAM).unwrap();
        let shown = |seeds: &[&[u8]]| bs58::encode(derive(seeds, &program)).into_string();
        assert_eq!(
            shown(&[b"vault", &[1; 32]]),
            "8BNdGZszABc6xYFGnZVmgftYoQaN18Ybs1DGyxbGxLF5"
        );
        assert_eq!(
            shown(&[b"paid", &[2; 32]]),
            "EHutfREQXovUDmBtEgExqwik8cHihgBfQbS8CxrsTfbq"
        );
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(key32("11111111111111111111111111111111"), Ok(SYSTEM));
        assert!(key32("1111111111111111111111111111111").is_err());
        assert!(key32("111111111111111111111111111111111").is_err());
        assert!(key32("0").is_err());
    }
}
