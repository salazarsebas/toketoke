//! Attestation v1, the message a guardian signs, for code that runs off chain. It derives the type hashes from the
//! type strings, so that it checks the contract's precomputed constants instead of repeating them.

use sha2::Sha256;
use sha3::{Digest, Keccak256};

pub type Word = [u8; 32];

const DOMAIN_TYPE: &str = "EIP712Domain(string name,string version)";
const SOURCE_EVENT_TYPE: &str =
    "SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)";
const TRANSFER_TYPE: &str = "TransferAttestation(uint8 action,SourceEvent source,\
    bytes32 destinationNetwork,bytes32 destinationContract,bytes32 asset,uint256 amount,\
    bytes recipient,uint32 guardianSet,uint64 expiry)";
const ROTATION_TYPE: &str = "GuardianRotation(bytes32 destinationNetwork,\
    bytes32 destinationContract,uint32 currentSet,bytes32[] keys,uint32 threshold,\
    uint64 overlap,uint64 expiry)";
const RESIGNATION_TYPE: &str =
    "GuardianResignation(bytes32 destinationNetwork,bytes32 destinationContract,bytes32 key)";
const VAULT_ROTATION_TYPE: &str = "VaultRotation(bytes32 destinationNetwork,\
    bytes32 destinationContract,uint32 guardianSet,uint32 currentVault,bytes[] keys,\
    uint32 threshold,bytes[] cosignerKeys,uint32 cosignerThreshold,bytes[] recoveryKeys,\
    uint32 recoveryThreshold,uint64 expiry)";
const ASSET_TYPE: &str = "Asset(bytes32 network,bytes token)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Action {
    /// Create the tokens of a deposit.
    Mint = 1,
    /// Pay the coins of a withdrawal.
    Release = 2,
    /// Take the coins at a deposit address into the vault. `source.id` is what the address stands for.
    Sweep = 3,
    /// Name new guardians. In this and the next two, `source.id` is the hash of the new groups.
    Propose = 4,
    /// The new guardians show that they can sign.
    Accept = 5,
    /// Name new guardians because the old ones are gone. Only recovery holders sign it.
    Recover = 6,
}

#[derive(Clone, Debug)]
pub struct SourceEvent {
    pub network: Word,
    pub emitter: Word,
    pub id: Word,
    pub index: u32,
}

#[derive(Clone, Debug)]
pub struct Transfer {
    pub action: Action,
    pub source: SourceEvent,
    pub destination_network: Word,
    pub destination_contract: Word,
    pub asset: Word,
    /// uint256, big-endian.
    pub amount: Word,
    pub recipient: Vec<u8>,
    pub guardian_set: u32,
    pub expiry: u64,
}

#[derive(Clone, Debug)]
pub struct Rotation {
    pub destination_network: Word,
    pub destination_contract: Word,
    pub current_set: u32,
    pub keys: Vec<Word>,
    pub threshold: u32,
    pub overlap: u64,
    pub expiry: u64,
}

/// Compressed secp256k1 public key.
pub type BitcoinKey = [u8; 33];

/// The keys of a new Bitcoin vault.
#[derive(Clone, Debug)]
pub struct VaultRotation {
    pub destination_network: Word,
    pub destination_contract: Word,
    pub guardian_set: u32,
    pub current_vault: u32,
    pub keys: Vec<BitcoinKey>,
    pub threshold: u32,
    pub cosigner_keys: Vec<BitcoinKey>,
    pub cosigner_threshold: u32,
    pub recovery_keys: Vec<BitcoinKey>,
    pub recovery_threshold: u32,
    pub expiry: u64,
}

impl SourceEvent {
    /// The replay key.
    pub fn key(&self) -> Word {
        let words = [self.network, self.emitter, self.id, uint(self.index)];
        struct_hash(SOURCE_EVENT_TYPE, &words)
    }
}

impl Transfer {
    pub fn digest(&self) -> Word {
        let full_type = [TRANSFER_TYPE, SOURCE_EVENT_TYPE].concat();
        let words = [
            uint(self.action as u8),
            self.source.key(),
            self.destination_network,
            self.destination_contract,
            self.asset,
            self.amount,
            keccak(&self.recipient),
            uint(self.guardian_set),
            uint(self.expiry),
        ];
        typed_digest(struct_hash(&full_type, &words))
    }
}

impl Rotation {
    pub fn digest(&self) -> Word {
        let words = [
            self.destination_network,
            self.destination_contract,
            uint(self.current_set),
            keccak(&self.keys.concat()),
            uint(self.threshold),
            uint(self.overlap),
            uint(self.expiry),
        ];
        typed_digest(struct_hash(ROTATION_TYPE, &words))
    }
}

impl VaultRotation {
    pub fn digest(&self) -> Word {
        let list = |keys: &[BitcoinKey]| {
            keccak(&keys.iter().map(|k| keccak(k)).collect::<Vec<_>>().concat())
        };
        let words = [
            self.destination_network,
            self.destination_contract,
            uint(self.guardian_set),
            uint(self.current_vault),
            list(&self.keys),
            uint(self.threshold),
            list(&self.cosigner_keys),
            uint(self.cosigner_threshold),
            list(&self.recovery_keys),
            uint(self.recovery_threshold),
            uint(self.expiry),
        ];
        typed_digest(struct_hash(VAULT_ROTATION_TYPE, &words))
    }
}

pub fn resignation_digest(
    destination_network: Word,
    destination_contract: Word,
    key: Word,
) -> Word {
    let words = [destination_network, destination_contract, key];
    typed_digest(struct_hash(RESIGNATION_TYPE, &words))
}

/// `token` is empty for the network's native coin.
pub fn asset_id(network: Word, token: &[u8]) -> Word {
    struct_hash(ASSET_TYPE, &[network, keccak(token)])
}

/// The 32 bytes an ed25519 guardian key signs (SEP-53 over the digest).
pub fn ed25519_message(digest: &Word) -> Word {
    let mut h = Sha256::new();
    h.update(b"Stellar Signed Message:\n");
    h.update(digest);
    h.finalize().into()
}

pub fn domain_separator() -> Word {
    struct_hash(DOMAIN_TYPE, &[keccak(b"toketoke"), keccak(b"1")])
}

fn typed_digest(struct_hash: Word) -> Word {
    keccak(&[&[0x19, 0x01][..], &domain_separator(), &struct_hash].concat())
}

fn struct_hash(type_string: &str, words: &[Word]) -> Word {
    keccak(&[&keccak(type_string.as_bytes())[..], &words.concat()].concat())
}

fn uint(v: impl Into<u64>) -> Word {
    let mut w = [0; 32];
    w[24..].copy_from_slice(&v.into().to_be_bytes());
    w
}

fn keccak(bytes: &[u8]) -> Word {
    Keccak256::digest(bytes).into()
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
