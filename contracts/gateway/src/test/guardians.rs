//! The two groups of guardians with their registries, and accounts to pay. The tests of the escrow use this file too.

use crate::{Attestation, Quorum};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use soroban_sdk::address_payload::AddressPayload;
use soroban_sdk::testutils::{Address as _, EnvTestConfig, Ledger, Register};
use soroban_sdk::{
    Address, BytesN, ConstructorArgs, ConversionError, Env, InvokeError, Vec as SVec, xdr,
};
use std::rc::Rc;
use std::vec::Vec;

pub const START: u64 = 1_800_000_000;
pub const VALIDITY: u64 = 86_400;

pub type Tried<T> = Result<Result<T, ConversionError>, Result<soroban_sdk::Error, InvokeError>>;

/// The contract error of a refused call.
pub fn code<T>(r: Tried<T>) -> u32 {
    match r {
        Err(Ok(e)) => e.get_code(),
        Err(Err(InvokeError::Contract(c))) => c,
        Err(Err(_)) => panic!("the host stopped the call"),
        Ok(_) => panic!("the call went through"),
    }
}

#[soroban_sdk::contract]
pub struct Wallet;
#[soroban_sdk::contractimpl]
impl Wallet {}

pub struct Group {
    pub registry: guardian_registry::GuardianRegistryClient<'static>,
    pub keys: Vec<SigningKey>,
    pub quorum: usize,
}

impl Group {
    /// The signatures of `signers` on `t` for this group's registry, taken as made by the first keys.
    pub fn signed_by(
        &self,
        t: &guardian_registry::Transfer,
        signers: &[SigningKey],
    ) -> Attestation {
        let env = &self.registry.env;
        let digest = self.registry.digest(t).to_array();
        let message =
            Sha256::digest([&b"Stellar Signed Message:\n"[..], &digest].concat()).to_vec();
        let signatures = signers
            .iter()
            .map(|k| BytesN::from_array(env, &k.sign(&message).to_bytes()));
        Attestation {
            guardian_set: t.guardian_set,
            expiry: t.expiry,
            quorum: Quorum {
                signers: (1 << signers.len()) - 1,
                signatures: SVec::from_iter(env, signatures),
            },
        }
    }

    pub fn attest(&self, t: &guardian_registry::Transfer) -> Attestation {
        self.signed_by(t, &self.keys[..self.quorum])
    }
}

/// The contract as it is compiled for the tests, or with `WASM=<folder>` the file that would be deployed.
pub fn deploy(
    env: &Env,
    at: &Address,
    name: &str,
    native: impl Register,
    args: impl ConstructorArgs,
) {
    match std::env::var("WASM") {
        Ok(folder) => {
            let code = std::fs::read(std::format!("{folder}/{name}.wasm")).unwrap();
            env.register_at(at, &code[..], args)
        }
        Err(_) => env.register_at(at, native, args),
    };
}

pub fn group(env: &Env, council: &Address, tag: u8, n: u8, quorum: u32) -> Group {
    let mut keys: Vec<_> = (0..n)
        .map(|i| SigningKey::from_bytes(&[tag + i; 32]))
        .collect();
    keys.sort_by_key(|k| k.verifying_key().to_bytes());
    let public = keys
        .iter()
        .map(|k| BytesN::from_array(env, &k.verifying_key().to_bytes()));
    let public = SVec::from_iter(env, public);
    let config = guardian_registry::Config {
        council: council.clone(),
        max_validity: VALIDITY,
        recovery_delay: 30 * 86_400,
    };
    let at = Address::generate(env);
    deploy(
        env,
        &at,
        "guardian_registry",
        guardian_registry::GuardianRegistry,
        (config, public, quorum),
    );
    Group {
        registry: guardian_registry::GuardianRegistryClient::new(env, &at),
        keys,
        quorum: quorum as usize,
    }
}

pub fn env() -> Env {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env.cost_estimate().disable_resource_limits();
    env.ledger().set_timestamp(START);
    env
}

/// A classic account with some of the network's own coin.
pub fn account(env: &Env, key: [u8; 32]) -> Address {
    let account_id = xdr::AccountId(xdr::PublicKey::PublicKeyTypeEd25519(xdr::Uint256(key)));
    let entry = xdr::AccountEntry {
        account_id: account_id.clone(),
        balance: 1_000_000_000,
        seq_num: xdr::SequenceNumber(0),
        num_sub_entries: 0,
        inflation_dest: None,
        flags: 0,
        home_domain: xdr::String32::default(),
        thresholds: xdr::Thresholds([1; 4]),
        signers: xdr::VecM::default(),
        ext: xdr::AccountEntryExt::V0,
    };
    let name = xdr::LedgerKey::Account(xdr::LedgerKeyAccount { account_id });
    let entry = xdr::LedgerEntry {
        last_modified_ledger_seq: 0,
        data: xdr::LedgerEntryData::Account(entry),
        ext: xdr::LedgerEntryExt::V0,
    };
    env.host()
        .add_ledger_entry(&Rc::new(name), &Rc::new(entry), None)
        .unwrap();
    let account = AddressPayload::AccountIdPublicKeyEd25519(BytesN::from_array(env, &key));
    account.to_address(env)
}
