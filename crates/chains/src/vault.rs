//! Vaults on networks with accounts: Ethereum, Solana and Starknet. One contract per network holds the coins, and this
//! is all that guardians and server know of it.
//!
//! Every amount is in units of the token on Stellar, which has 7 decimals. A vault counts in the same units, so only
//! the module of a network knows how many wei, lamports or fri one of them is.

use std::collections::{BTreeMap, HashSet};

use async_trait::async_trait;
use bitcoin::{
    key::Secp256k1,
    secp256k1::{
        Message, PublicKey, SecretKey,
        ecdsa::{RecoverableSignature, RecoveryId},
    },
};
use sha3::{Digest, Keccak256};
use toketoke_attestation::{Action, SourceEvent, Transfer, Word, asset_id};
use toketoke_bitcoin::{
    hash::{Native, Sha256},
    script::{self, Party},
};

/// A guardian as the vaults know it: the last 20 bytes of the Keccak-256 of its secp256k1 key, like an Ethereum address.
pub type Guardian = [u8; 20];
/// `r`, `s` and `v`, which is 27 or 28.
pub type Signature = [u8; 65];

/// The tokens are gone when a release is signed, so what it says stays true.
const NEVER: u64 = u64::MAX;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// No answer, or none that makes sense. Ask again later.
    #[error("{0}")]
    Unreachable(String),
    /// The network answered and said no.
    #[error("refused: {0}")]
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A vault, and the contract on Stellar that belongs to it. Both are in everything that is signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// Id of the Stellar network.
    pub stellar: Word,
    /// Contract id of the gateway.
    pub gateway: Word,
    /// Ethereum: the chain id. Solana: the genesis hash. Starknet: the chain id. Numbers are big-endian.
    pub network: Word,
    /// Address of the vault, with zeros in front if the network has shorter ones.
    pub vault: Word,
    /// Contract of the coin on its network. Empty for the native coin.
    pub coin: Vec<u8>,
}

/// Coins that a vault took in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deposit {
    /// Never the same for two deposits of a vault. Ethereum and Starknet: the number that the vault gave it, big-endian.
    /// Solana: the address of its record.
    pub id: Word,
    /// What the address stands for that the coins were sent to.
    pub commit: Word,
    pub units: u64,
    /// The transaction that moved the coins into the vault, as explorers write it. Empty if the network does not say.
    pub tx: String,
}

/// A withdrawal that a vault pays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The gateway's id of the withdrawal. A vault pays each id once.
    pub id: Word,
    pub recipient: Word,
    pub units: u64,
}

impl Route {
    pub fn asset(&self) -> Word {
        asset_id(self.network, &self.coin)
    }

    /// What a deposit address stands for. The salt makes several addresses for one recipient.
    pub fn commit(&self, salt: u32, to: &Party) -> Word {
        let gateway = Party::Contract(self.gateway);
        script::deposit_commit(&Native, &self.stellar, salt, &gateway, to)
    }

    /// The same for an account that an exchange shares among its customers: `memo` says whose the coins are.
    pub fn inner(&self, salt: u32, to: &Party, memo: Option<u64>) -> Word {
        with_memo(self.commit(salt, to), memo)
    }

    /// What guardians attest to one of the two registries on Stellar. `recipient` is an XDR `ScAddress`, and `memo` the
    /// one that the deposit address stands for. With a memo the index is another one, which keeps the attested id from
    /// passing for the id of a deposit without a memo: that would create the tokens twice.
    pub fn credit(
        &self,
        deposit: &Deposit,
        recipient: Vec<u8>,
        memo: Option<u64>,
        registry: Word,
        guardian_set: u32,
        expiry: u64,
    ) -> Transfer {
        Transfer {
            action: Action::Mint,
            source: SourceEvent {
                network: self.network,
                emitter: self.vault,
                id: with_memo(deposit.id, memo),
                index: memo.is_some().into(),
            },
            destination_network: self.stellar,
            destination_contract: registry,
            asset: self.asset(),
            amount: word(deposit.units),
            recipient,
            guardian_set,
            expiry,
        }
    }

    /// What guardians sign to have the vault pay. `set` is the vault's current set number.
    pub fn release(&self, release: &Release, set: u32) -> Transfer {
        Transfer {
            action: Action::Release,
            source: SourceEvent {
                network: self.stellar,
                emitter: self.gateway,
                id: release.id,
                index: 0,
            },
            destination_network: self.network,
            destination_contract: self.vault,
            asset: self.asset(),
            amount: word(release.units),
            recipient: release.recipient.to_vec(),
            guardian_set: set,
            expiry: NEVER,
        }
    }

    /// Both groups sign it to have the vault take in what waits at the address of `commit`. Like all that follow, it is
    /// only good for the 7 days before `expiry`, and `set` is the vault's current set number.
    pub fn sweep(&self, commit: Word, set: u32, expiry: u64) -> Transfer {
        self.own(Action::Sweep, commit, set, expiry)
    }

    /// Both groups sign it to name the groups with this [`Groups::hash`] as the next ones.
    pub fn propose(&self, groups: Word, set: u32, expiry: u64) -> Transfer {
        self.own(Action::Propose, groups, set, expiry)
    }

    /// The operators and co-signers of the new groups sign it to take over. It carries the number that they will have.
    pub fn accept(&self, groups: Word, set: u32, expiry: u64) -> Transfer {
        self.own(Action::Accept, groups, set.saturating_add(1), expiry)
    }

    /// The recovery holders sign it to name new groups once the guardians have been silent for long enough.
    pub fn recover(&self, groups: Word, set: u32, expiry: u64) -> Transfer {
        self.own(Action::Recover, groups, set, expiry)
    }

    /// An order to the vault about itself. It pays nobody.
    fn own(&self, action: Action, id: Word, guardian_set: u32, expiry: u64) -> Transfer {
        Transfer {
            action,
            source: SourceEvent {
                network: self.network,
                emitter: self.vault,
                id,
                index: 0,
            },
            destination_network: self.network,
            destination_contract: self.vault,
            asset: self.asset(),
            amount: [0; 32],
            recipient: Vec::new(),
            guardian_set,
            expiry,
        }
    }
}

/// Binds a memo to a commit or to the id of a deposit. Without a memo both stay what they are.
pub fn with_memo(word: Word, memo: Option<u64>) -> Word {
    match memo {
        Some(memo) => Native.sha256(&[&word[..], &memo.to_be_bytes()].concat()),
        None => word,
    }
}

/// What a deposit address stands for when `refund`, an address on the vault's network, can take back what was not
/// swept. `inner` comes from [`Route::inner`].
pub fn refundable(inner: &Word, refund: &Word) -> Word {
    Keccak256::digest([&inner[..], refund].concat()).into()
}

/// A number as 32 big-endian bytes.
pub fn word(n: u64) -> Word {
    let mut word = [0; 32];
    word[24..].copy_from_slice(&n.to_be_bytes());
    word
}

pub fn guardian(key: &SecretKey) -> Guardian {
    name(&PublicKey::from_secret_key(&Secp256k1::signing_only(), key))
}

fn name(key: &PublicKey) -> Guardian {
    let hash = Keccak256::digest(&key.serialize_uncompressed()[1..]);
    let mut name = [0; 20];
    name.copy_from_slice(&hash[12..]);
    name
}

pub fn sign(key: &SecretKey, digest: &Word) -> Signature {
    let message = Message::from_digest(*digest);
    let signature = Secp256k1::signing_only().sign_ecdsa_recoverable(&message, key);
    let (v, rs) = signature.serialize_compact();
    let mut out = [0; 65];
    out[..64].copy_from_slice(&rs);
    // The other two ids need an r that nobody can find.
    out[64] = if v.to_i32() == 0 { 27 } else { 28 };
    out
}

/// Whose signature of `digest` this is.
pub fn signer(digest: &Word, signature: &Signature) -> Option<Guardian> {
    let v = match signature[64] {
        27 => 0,
        28 => 1,
        _ => return None,
    };
    let v = RecoveryId::from_i32(v).ok()?;
    let signature = RecoverableSignature::from_compact(&signature[..64], v).ok()?;
    // Every signature has a twin with another `s`, and the vaults take only the one with the lower.
    let mut lower = signature.to_standard();
    lower.normalize_s();
    if lower != signature.to_standard() {
        return None;
    }
    let message = Message::from_digest(*digest);
    let key = Secp256k1::verification_only().recover_ecdsa(&message, &signature);
    key.ok().map(|key| name(&key))
}

/// Some guardians, in ascending order, and how many of them have to sign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub names: Vec<Guardian>,
    pub quorum: u8,
}

impl Group {
    /// The places of the first `quorum` of them who signed `digest`, each with its signature, in ascending order. What
    /// else is in `signatures` is left out. `Refused` if too few signed.
    pub(crate) fn pick(
        &self,
        digest: &Word,
        signatures: &[Signature],
    ) -> Result<Vec<(usize, Signature)>> {
        let signed: BTreeMap<_, _> = signatures
            .iter()
            .filter_map(|signature| {
                let who = signer(digest, signature)?;
                let place = self.names.iter().position(|name| *name == who)?;
                Some((place, *signature))
            })
            .collect();
        let quorum = usize::from(self.quorum);
        if signed.len() < quorum {
            let have = signed.len();
            return Err(Error::Refused(format!(
                "{have} of {quorum} signatures of a group"
            )));
        }
        Ok(signed.into_iter().take(quorum).collect())
    }
}

/// All who have a say in a vault. Its guardians can replace them, and the recovery holders can when the guardians are
/// gone. Recovery holders never move a coin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Groups {
    pub operators: Group,
    pub cosigners: Group,
    pub recovery: Group,
}

impl Groups {
    /// The bytes that a vault takes and hashes, or `None` if it would refuse them: every quorum is more than half of its
    /// group, and nobody is named twice.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let groups = [&self.operators, &self.cosigners, &self.recovery];
        let mut sizes = Vec::new();
        for group in groups {
            let (size, quorum) = (group.names.len(), usize::from(group.quorum));
            let ascending = group.names.is_sorted_by(|a, b| a < b);
            if quorum > size || quorum <= size / 2 || !ascending {
                return None;
            }
            sizes.push(u8::try_from(size).ok()?);
        }
        let names: Vec<_> = groups.iter().flat_map(|g| &g.names).collect();
        if names.iter().collect::<HashSet<_>>().len() != names.len() {
            return None;
        }
        let mut bytes = groups.map(|g| g.quorum).to_vec();
        bytes.extend(sizes);
        bytes.extend(names.into_iter().flatten());
        Some(bytes)
    }

    /// What [`Route::propose`], [`Route::accept`] and [`Route::recover`] name the groups by.
    pub fn hash(&self) -> Option<Word> {
        self.encode().map(|bytes| Keccak256::digest(bytes).into())
    }

    /// Reads what [`Groups::encode`] writes, and nothing else.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (&[a, b, c, operators, cosigners, recovery], names) = bytes.split_first_chunk::<6>()?;
        let (mut names, _) = names.as_chunks::<20>();
        let mut group = |quorum, size: u8| {
            let (first, rest) = names.split_at_checked(size.into())?;
            names = rest;
            let names = first.to_vec();
            Some(Group { names, quorum })
        };
        let groups = Groups {
            operators: group(a, operators)?,
            cosigners: group(b, cosigners)?,
            recovery: group(c, recovery)?,
        };
        (groups.encode()? == bytes).then_some(groups)
    }
}

/// Who signs for a vault now. Everything that they sign names `set`, which grows by one with every change, so what was
/// signed for an earlier one is worth nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guardians {
    pub set: u32,
    pub groups: Groups,
}

/// Groups that were named and have not taken over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub groups: Groups,
    /// When they were named, in unix seconds.
    pub since: u64,
    /// Named by the recovery holders, so that they wait for `delay`, and not by the guardians.
    pub recovery: bool,
}

/// All that a vault says about its keys, of one block. Times are in seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub guardians: Guardians,
    pub pending: Option<Pending>,
    /// The last call that proved that both groups are there.
    pub active: u64,
    /// So long after `active` the recovery holders can name new groups.
    pub quiet: u64,
    /// So long do those wait before they can take over.
    pub delay: u64,
}

/// One server of a network. A guardian asks two of them.
#[async_trait]
pub trait Vault: Send + Sync {
    fn route(&self) -> &Route;

    /// Which network the server serves, to compare with `route().network`.
    async fn network(&self) -> Result<Word>;

    /// Reads an address as people write it. `None` if it is wrong, also if only its checksum is.
    fn parse_address(&self, text: &str) -> Option<Word>;
    fn show_address(&self, address: &Word) -> String;

    /// Where to send coins for `commit`.
    fn deposit_address(&self, commit: &Word) -> Word;

    /// Whether the vault can pay `recipient`, as the chain stands now. A chain that asks nobody keeps the default.
    async fn accepts(&self, _recipient: &Word) -> Result<bool> {
        Ok(true)
    }

    /// What the wallet at `refund` has to send to take back all that waits at the address of `refundable(inner, refund)`,
    /// in the form that wallets of the network take. It needs no guardian. [`Vault::waiting`] tells what is there.
    fn refund(&self, inner: &Word, refund: &Word) -> serde_json::Value;

    /// Who signs for the vault, as of the newest block.
    async fn guardians(&self) -> Result<Guardians>;

    /// The same with all that can change it.
    async fn keys(&self) -> Result<Keys>;

    /// The deposit with this id, once nothing can undo it. `tx` says where to look and is not believed.
    async fn deposit(&self, id: &Word, tx: &str) -> Result<Option<Deposit>>;

    /// Whether the vault paid this withdrawal, once nothing can undo it.
    async fn released(&self, id: &Word) -> Result<bool>;

    /// All that the vault holds, as of the newest block that nothing can undo.
    async fn held(&self) -> Result<u64>;

    /// Newest block and its time in unix seconds, for the status page.
    async fn tip(&self) -> Result<(u64, u64)>;

    /// Units that wait at the addresses of `commits` right now.
    async fn waiting(&self, commits: &[Word]) -> Result<Vec<u64>>;

    /// Deposits that nothing can undo anymore. A network that lists them returns all since `cursor`, which is what the
    /// last call returned, also of commits that the caller does not know. Where a deposit is found by its address,
    /// `known` has the commits to ask about and how many deposits of each the caller has seen. A deposit may come twice.
    async fn deposits(
        &self,
        known: &[(Word, u32)],
        cursor: Option<&str>,
    ) -> Result<(Vec<Deposit>, String)>;
}

/// A transaction that costs us the network's fee and gives us no power: anybody may send the same. Signatures are of any
/// guardians, in any order, and the network's module picks as many as the vault wants. All have to be for the set that
/// the vault has now.
#[derive(Clone, Debug)]
pub enum Call {
    /// Move the coins at the address of `commit` into the vault. `known` counts the deposits it had before.
    Sweep {
        commit: Word,
        known: u32,
        expiry: u64,
        signatures: Vec<Signature>,
    },
    Release {
        release: Release,
        signatures: Vec<Signature>,
    },
    /// Name the next groups, or the current ones as a sign of life.
    Propose {
        groups: Groups,
        expiry: u64,
        signatures: Vec<Signature>,
    },
    /// Have the pending groups take over. The signatures are theirs.
    Accept {
        expiry: u64,
        signatures: Vec<Signature>,
    },
    /// Name the next groups in place of guardians who are gone. The signatures are of the recovery holders.
    Recover {
        groups: Groups,
        expiry: u64,
        signatures: Vec<Signature>,
    },
}

/// Signed and not sent. It is stored before it is sent for the first time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// The transaction id as explorers write it.
    pub tx: String,
    pub envelope: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// In a block, and it did what it should.
    Applied,
    /// In a block, and it did nothing.
    Failed,
    /// May still get into a block.
    Open,
    /// Never will, for certain.
    Dead,
}

/// Our own account on a network, which pays for the calls. It sends one transaction at a time.
#[async_trait]
pub trait Courier: Vault {
    fn account(&self) -> String;

    /// What the account has left, and what it should have, in millionths of the network's coin.
    async fn funds(&self) -> Result<(u64, u64)>;

    /// Builds and signs. `Refused` if the network says that the call would fail.
    async fn prepare(&self, call: &Call) -> Result<Prepared>;

    /// Looks the transaction up, and sends the same bytes again while it can still get into a block.
    async fn send(&self, tx: &Prepared) -> Result<Fate>;
}

/// Which module speaks to a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ethereum,
    Solana,
    Starknet,
}

/// Opens one server of a network. `start` is the block that the vault was made in. `key` is the secret of our account
/// there, and who only reads has none.
pub fn open(
    kind: Kind,
    url: &str,
    route: Route,
    start: u64,
    key: Option<[u8; 32]>,
) -> Result<Box<dyn Courier>> {
    Ok(match kind {
        Kind::Ethereum => Box::new(crate::ethereum::Ethereum::new(url, route, start, key)?),
        Kind::Solana => Box::new(crate::solana::Solana::new(url, route, start, key)?),
        Kind::Starknet => Box::new(crate::starknet::Starknet::new(url, route, start, key)?),
    })
}
