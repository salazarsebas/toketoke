//! What Starknet computes from a few values: selectors, contract addresses, and the INVOKE v3 transaction with its
//! hash and signature.

use serde::{Deserialize, Serialize};
use sha3::{Digest, Keccak256};
use starknet_crypto::{Felt, pedersen_hash, poseidon_hash_many, rfc6979_generate_k, sign};

use super::u128_of;
use crate::vault::{Error, Result};

/// The class of our accounts: OpenZeppelin's account 1.0.0, which devnet and Sepolia both have declared.
pub(super) const ACCOUNT_CLASS: Felt =
    Felt::from_hex_unchecked("0x05b4b537eaa2399e3aa99c4e2e0208ebd6c71bc1467938cd52c798c601e43564");

/// Version 3, and 3 plus 2^128, which signs a transaction that can only be used for an estimate.
pub(super) const INVOKE: Felt = Felt::THREE;
pub(super) const ESTIMATE: Felt = Felt::from_hex_unchecked("0x100000000000000000000000000000003");

pub(super) fn selector(name: &str) -> Felt {
    let mut hash: [u8; 32] = Keccak256::digest(name).into();
    // A felt holds 250 bits of the hash.
    hash[0] &= 0x03;
    Felt::from_bytes_be(&hash)
}

/// The address of the contract that `deployer` makes, as the network computes it.
pub(super) fn contract_address(deployer: Felt, salt: Felt, class: Felt, calldata: &[Felt]) -> Felt {
    let prefix = Felt::from_bytes_be_slice(b"STARKNET_CONTRACT_ADDRESS");
    let hash = hash_array(&[prefix, deployer, salt, class, hash_array(calldata)]);
    // Addresses are below 2^251 - 256. A hash is below the prime, which is less than twice that.
    let bound = Felt::from_hex_unchecked(
        "0x7ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff00",
    );
    if hash.to_bytes_be() < bound.to_bytes_be() {
        hash
    } else {
        hash - bound
    }
}

pub(super) fn account_address(public_key: Felt) -> Felt {
    contract_address(Felt::ZERO, public_key, ACCOUNT_CLASS, &[public_key])
}

fn hash_array(data: &[Felt]) -> Felt {
    let hash = data.iter().fold(Felt::ZERO, |h, x| pedersen_hash(&h, x));
    pedersen_hash(&hash, &Felt::from(data.len()))
}

/// The calldata of an account that makes one call.
pub(super) fn execute(to: Felt, function: &str, calldata: &[Felt]) -> Vec<Felt> {
    let mut out = vec![
        Felt::ONE,
        to,
        selector(function),
        Felt::from(calldata.len()),
    ];
    out.extend_from_slice(calldata);
    out
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(super) struct Bound {
    pub max_amount: Felt,
    pub max_price_per_unit: Felt,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(super) struct Bounds {
    pub l1_gas: Bound,
    pub l2_gas: Bound,
    pub l1_data_gas: Bound,
}

impl Bounds {
    /// What the network may take at most, in fri.
    pub fn most(&self) -> Result<u128> {
        let mut sum = 0u128;
        for bound in [self.l1_gas, self.l2_gas, self.l1_data_gas] {
            let amount = u128_of(bound.max_amount)?;
            sum = sum.saturating_add(amount.saturating_mul(u128_of(bound.max_price_per_unit)?));
        }
        Ok(sum)
    }
}

/// An INVOKE v3 as `starknet_addInvokeTransaction` takes it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Invoke {
    #[serde(rename = "type")]
    pub kind: String,
    pub version: Felt,
    pub sender_address: Felt,
    pub calldata: Vec<Felt>,
    pub signature: Vec<Felt>,
    pub nonce: Felt,
    pub resource_bounds: Bounds,
    pub tip: Felt,
    pub paymaster_data: Vec<Felt>,
    pub account_deployment_data: Vec<Felt>,
    pub nonce_data_availability_mode: String,
    pub fee_data_availability_mode: String,
}

impl Invoke {
    pub fn new(version: Felt, sender: Felt, calldata: Vec<Felt>, nonce: Felt) -> Self {
        Self {
            kind: "INVOKE".to_owned(),
            version,
            sender_address: sender,
            calldata,
            signature: Vec::new(),
            nonce,
            resource_bounds: Bounds::default(),
            tip: Felt::ZERO,
            paymaster_data: Vec::new(),
            account_deployment_data: Vec::new(),
            nonce_data_availability_mode: "L1".to_owned(),
            fee_data_availability_mode: "L1".to_owned(),
        }
    }

    /// The transaction hash, for data that is available on L1 and nothing else set.
    pub fn hash(&self, chain: Felt) -> Felt {
        let bounds = &self.resource_bounds;
        let fees = poseidon_hash_many(&[
            self.tip,
            packed(b"L1_GAS", &bounds.l1_gas),
            packed(b"L2_GAS", &bounds.l2_gas),
            packed(b"L1_DATA", &bounds.l1_data_gas),
        ]);
        poseidon_hash_many(&[
            Felt::from_bytes_be_slice(b"invoke"),
            self.version,
            self.sender_address,
            fees,
            poseidon_hash_many(&self.paymaster_data),
            chain,
            self.nonce,
            // Both data availability modes are L1, which is 0.
            Felt::ZERO,
            poseidon_hash_many(&self.account_deployment_data),
            poseidon_hash_many(&self.calldata),
        ])
    }

    /// Signs and returns the hash.
    pub fn sign(&mut self, key: &Felt, chain: Felt) -> Result<Felt> {
        let hash = self.hash(chain);
        let k = rfc6979_generate_k(&hash, key, None);
        let signature =
            sign(key, &hash, &k).map_err(|e| Error::Refused(format!("cannot sign: {e}")))?;
        self.signature = vec![signature.r, signature.s];
        Ok(hash)
    }
}

/// A resource with its bounds as one felt: 7 bytes of name, 8 of amount and 16 of price.
fn packed(name: &[u8], bound: &Bound) -> Felt {
    let mut bytes = [0; 32];
    bytes[8 - name.len()..8].copy_from_slice(name);
    bytes[8..16].copy_from_slice(&bound.max_amount.to_bytes_be()[24..]);
    bytes[16..].copy_from_slice(&bound.max_price_per_unit.to_bytes_be()[16..]);
    Felt::from_bytes_be(&bytes)
}

#[cfg(test)]
mod tests {
    //! The answers are those of starknet.js.

    use starknet_crypto::get_public_key;

    use super::*;

    fn felt(hex: &str) -> Felt {
        Felt::from_hex_unchecked(hex)
    }

    #[test]
    fn an_account_follows_from_its_key() {
        let public = get_public_key(&felt("0x1234"));
        assert_eq!(
            account_address(public),
            felt("0x34057df49bad9d59c98523c4abcf03ea95a17280022ab44259c5a5978fdaff5")
        );
    }

    #[test]
    fn a_selector() {
        assert_eq!(
            selector("Deposit"),
            felt("0x9149d2123147c5f43d258257fef0b7b969db78269369ebcf5ebb9eef8592f2")
        );
    }

    #[test]
    fn a_transaction_hash() {
        let mut tx = Invoke::new(
            INVOKE,
            felt("0x123"),
            vec![felt("0x1"), felt("0x456"), felt("0x789")],
            felt("0x7"),
        );
        let bound = |amount: u64, price: u64| Bound {
            max_amount: amount.into(),
            max_price_per_unit: price.into(),
        };
        tx.resource_bounds = Bounds {
            l1_gas: bound(1, 2),
            l2_gas: bound(3_000_000, 4_000_000_000),
            l1_data_gas: bound(5, 6),
        };
        assert_eq!(
            tx.hash(Felt::from_bytes_be_slice(b"SN_SEPOLIA")),
            felt("0x335e20d19562c35fcd512d81d4f29c603f3c83009d8507bcd262c30f39785ea")
        );
    }
}
