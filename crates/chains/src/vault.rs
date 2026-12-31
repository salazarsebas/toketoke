//! Vaults on networks with accounts: Ethereum, Solana and Starknet. One contract per network holds the coins, and this
//! is all that guardians and server know of it.
//!
//! Every amount is in units of the token on Stellar, which has 7 decimals. A vault counts in the same units, so only
//! the module of a network knows how many wei, lamports or fri one of them is.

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
    hash::Native,
    script::{self, Party},
};

/// A guardian as the vaults know it: the last 20 bytes of the Keccak-256 of its secp256k1 key, like an Ethereum address.
pub type Guardian = [u8; 20];
/// `r`, `s` and `v`, which is 27 or 28.
pub type Signature = [u8; 65];

/// The keys of a vault are fixed, so it only ever has this set.
const ONLY_SET: u32 = 1;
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

    /// What guardians attest to one of the two registries on Stellar. `recipient` is an XDR `ScAddress`.
    pub fn credit(
        &self,
        deposit: &Deposit,
        recipient: Vec<u8>,
        registry: Word,
        guardian_set: u32,
        expiry: u64,
    ) -> Transfer {
        Transfer {
            action: Action::Mint,
            source: SourceEvent {
                network: self.network,
                emitter: self.vault,
                id: deposit.id,
                index: 0,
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

    /// What guardians sign to have the vault pay.
    pub fn release(&self, release: &Release) -> Transfer {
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
            guardian_set: ONLY_SET,
            expiry: NEVER,
        }
    }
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
    let message = Message::from_digest(*digest);
    let key = Secp256k1::verification_only().recover_ecdsa(&message, &signature);
    key.ok().map(|key| name(&key))
}

/// The guardians of a vault. Both groups have to sign a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guardians {
    /// In ascending order, like the co-signers.
    pub operators: Vec<Guardian>,
    pub operator_quorum: usize,
    pub cosigners: Vec<Guardian>,
    pub cosigner_quorum: usize,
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

    /// The keys that the vault was made with.
    async fn guardians(&self) -> Result<Guardians>;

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

/// A transaction that costs us the network's fee and gives us no power: anybody may send the same.
#[derive(Clone, Debug)]
pub enum Call {
    /// Move the coins at the address of `commit` into the vault. `known` counts the deposits it had before.
    Sweep { commit: Word, known: u32 },
    Release {
        release: Release,
        /// Of any guardians, in any order. The network's module picks as many as the vault wants.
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
