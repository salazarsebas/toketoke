//! The keys of one operator or co-signer.

use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use ed25519_dalek::SigningKey;
use serde::Deserialize;
use toketoke_chains::btc::{bitcoin::secp256k1::SecretKey, payout};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Operator,
    Cosigner,
}

impl Role {
    pub fn plural(self) -> &'static str {
        match self {
            Role::Operator => "operators",
            Role::Cosigner => "co-signers",
        }
    }
}

pub struct Identity {
    pub role: Role,
    pub bitcoin: SecretKey,
    /// Every operator has one. A co-signer needs it for the vaults of other networks only, and the bridge for Bitcoin
    /// never takes it.
    pub attestation: Option<SigningKey>,
    /// Signs what vaults of other networks pay.
    pub message: Option<SecretKey>,
}

/// `{ "role": "operator", "bitcoin_key": "<hex>", "attestation_key": "<hex>", "message_key": "<hex>" }`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    role: Option<Role>,
    bitcoin_key: Option<String>,
    attestation_key: Option<String>,
    message_key: Option<String>,
}

impl File {
    fn read(path: &Path) -> Result<Self, String> {
        let bytes = read_private(path)?;
        // The parse error would quote the file, which holds keys.
        serde_json::from_slice(&bytes)
            .map_err(|_| format!("{}: not an identity file", path.display()))
    }
}

/// Reads a file with a key in it, unless others on the machine can read it too.
pub fn read_private(path: &Path) -> Result<Vec<u8>, String> {
    let with_path = |e: std::io::Error| format!("{}: {e}", path.display());
    if fs::metadata(path).map_err(with_path)?.permissions().mode() & 0o077 != 0 {
        return Err(format!(
            "{}: others can read it, run chmod 600",
            path.display()
        ));
    }
    fs::read(path).map_err(with_path)
}

fn key(hex_text: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(hex_text).map_err(|_| "a key is not hex")?;
    bytes
        .try_into()
        .map_err(|_| "a key is not 32 bytes long".into())
}

impl Identity {
    pub fn new(
        role: Role,
        bitcoin: [u8; 32],
        attestation: Option<[u8; 32]>,
    ) -> Result<Self, String> {
        let bitcoin = SecretKey::from_slice(&bitcoin).map_err(|e| e.to_string())?;
        let attestation = attestation.map(|seed| SigningKey::from_bytes(&seed));
        if role == Role::Operator && attestation.is_none() {
            return Err("an operator needs an attestation_key".into());
        }
        Ok(Identity {
            role,
            bitcoin,
            attestation,
            message: None,
        })
    }

    pub fn with_message_key(mut self, key: [u8; 32]) -> Result<Self, String> {
        self.message = Some(SecretKey::from_slice(&key).map_err(|e| e.to_string())?);
        Ok(self)
    }

    /// Refuses a file that others on the machine can read.
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::read(path)?;
        let (Some(role), Some(bitcoin)) = (file.role, file.bitcoin_key) else {
            return Err(format!(
                "{}: a guardian needs a role and a bitcoin_key",
                path.display()
            ));
        };
        let attestation = file.attestation_key.as_deref().map(key).transpose()?;
        let identity = Identity::new(role, key(&bitcoin)?, attestation)?;
        match file.message_key {
            Some(message) => identity.with_message_key(key(&message)?),
            None => Ok(identity),
        }
    }

    /// Only the key for vaults of other networks. A recovery holder's file has no other.
    pub fn load_message_key(path: &Path) -> Result<SecretKey, String> {
        let text = File::read(path)?.message_key;
        let text = text.ok_or_else(|| format!("{}: it has no message_key", path.display()))?;
        SecretKey::from_slice(&key(&text)?).map_err(|e| e.to_string())
    }

    /// The public key in the vault script.
    pub fn bitcoin_public(&self) -> [u8; 33] {
        payout::public_key(&self.bitcoin)
    }
}
