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
    role: Role,
    bitcoin_key: String,
    attestation_key: Option<String>,
    message_key: Option<String>,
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
        let with_path = |e: std::io::Error| format!("{}: {e}", path.display());
        if fs::metadata(path).map_err(with_path)?.permissions().mode() & 0o077 != 0 {
            return Err(format!(
                "{}: others can read it, run chmod 600",
                path.display()
            ));
        }
        // The parse error would quote the file, which holds keys.
        let file: File = serde_json::from_slice(&fs::read(path).map_err(with_path)?)
            .map_err(|_| format!("{}: not an identity file", path.display()))?;
        let attestation = file.attestation_key.as_deref().map(key).transpose()?;
        let identity = Identity::new(file.role, key(&file.bitcoin_key)?, attestation)?;
        match file.message_key {
            Some(message) => identity.with_message_key(key(&message)?),
            None => Ok(identity),
        }
    }

    /// The public key in the vault script.
    pub fn bitcoin_public(&self) -> [u8; 33] {
        payout::public_key(&self.bitcoin)
    }
}
