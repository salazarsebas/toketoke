//! Attestation version 1: EIP-712 encoding of the three messages guardians sign.
//!
//! Every value is hashed as a 32-byte big-endian word and every variable-length value is
//! replaced by its keccak256, so two different messages can never share a preimage.

use soroban_sdk::{
    Address, Bytes, BytesN, Env, Vec, address_payload::AddressPayload, contracttype, crypto::Hash,
    xdr::ToXdr,
};

/// keccak256(EIP712Domain(name="toketoke", version="1"))
const DOMAIN_SEPARATOR: [u8; 32] =
    hex("3d5732ae00845f5901fa0961a5e4c2c4f88e594f4ed0d5d5800c89e2790e0f05");
/// keccak256("SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)")
const SOURCE_EVENT_TYPE: [u8; 32] =
    hex("7e495be2c81e72bb67a9f41b762c63c3af9e922f652e18a4a9064a4e1cc96b6f");
/// keccak256 of the full TransferAttestation type string, including the nested SourceEvent
const TRANSFER_TYPE: [u8; 32] =
    hex("5af9eafe2a7bf5eb34fddc1dc7e2ba6d3437814d54986e2834aa0d8b0f025766");
const ROTATION_TYPE: [u8; 32] =
    hex("cb5620af04ee13ca7d0fb055e9a11222311d2930b280cbf2973d58fa28a4ffa3");
const RESIGNATION_TYPE: [u8; 32] =
    hex("27e5eed239277de738bdbe7a683e6a45cbb784394c9afa79bc1fa68e2b5f8618");

const SEP53_PREFIX: &[u8; 24] = b"Stellar Signed Message:\n";

/// This contract only ever issues, so the action is a constant and never an argument.
pub const ACTION_MINT: u32 = 1;

/// Where the attested event happened.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceEvent {
    pub network: BytesN<32>,
    pub emitter: BytesN<32>,
    pub id: BytesN<32>,
    pub index: u32,
}

/// The part of a transfer attestation the caller supplies. Destination network, destination
/// contract (this one) and action are filled in by the contract itself.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transfer {
    pub source: SourceEvent,
    pub asset: BytesN<32>,
    pub amount: u128,
    pub recipient: Address,
    pub guardian_set: u32,
    pub expiry: u64,
}

pub fn event_key(env: &Env, e: &SourceEvent) -> BytesN<32> {
    let mut w = Words::<5>::new(&SOURCE_EVENT_TYPE);
    w.bytes(&e.network.to_array());
    w.bytes(&e.emitter.to_array());
    w.bytes(&e.id.to_array());
    w.uint(e.index.into());
    w.keccak(env)
}

pub fn transfer_digest(env: &Env, action: u32, t: &Transfer, event_key: &BytesN<32>) -> BytesN<32> {
    // ScVal::Address is a 4-byte tag followed by the ScAddress the spec asks for.
    let recipient = t.recipient.clone().to_xdr(env).slice(4..);
    let mut w = Words::<10>::new(&TRANSFER_TYPE);
    w.uint(action.into());
    w.bytes(&event_key.to_array());
    w.destination(env);
    w.bytes(&t.asset.to_array());
    w.uint(t.amount);
    w.bytes(&env.crypto().keccak256(&recipient).to_array());
    w.uint(t.guardian_set.into());
    w.uint(t.expiry.into());
    typed_digest(env, &w.keccak(env))
}

pub fn rotation_digest(
    env: &Env,
    current_set: u32,
    keys: &Vec<BytesN<32>>,
    threshold: u32,
    overlap: u64,
    expiry: u64,
) -> BytesN<32> {
    let mut packed = Bytes::new(env);
    for key in keys.iter() {
        packed.append(key.as_ref());
    }
    let mut w = Words::<8>::new(&ROTATION_TYPE);
    w.destination(env);
    w.uint(current_set.into());
    w.bytes(&env.crypto().keccak256(&packed).to_array());
    w.uint(threshold.into());
    w.uint(overlap.into());
    w.uint(expiry.into());
    typed_digest(env, &w.keccak(env))
}

pub fn resignation_digest(env: &Env, key: &BytesN<32>) -> BytesN<32> {
    let mut w = Words::<4>::new(&RESIGNATION_TYPE);
    w.destination(env);
    w.bytes(&key.to_array());
    typed_digest(env, &w.keccak(env))
}

/// SEP-53 hash of a digest: the 32 bytes an ed25519 guardian key signs.
pub fn ed25519_message(env: &Env, digest: &BytesN<32>) -> Hash<32> {
    let mut m = [0u8; 56];
    m[..24].copy_from_slice(SEP53_PREFIX);
    m[24..].copy_from_slice(&digest.to_array());
    env.crypto().sha256(&Bytes::from_array(env, &m))
}

fn typed_digest(env: &Env, struct_hash: &BytesN<32>) -> BytesN<32> {
    let mut m = [0u8; 66];
    m[0] = 0x19;
    m[1] = 0x01;
    m[2..34].copy_from_slice(&DOMAIN_SEPARATOR);
    m[34..].copy_from_slice(&struct_hash.to_array());
    env.crypto().keccak256(&Bytes::from_array(env, &m)).into()
}

/// Fixed number of 32-byte words, filled in order. A count mismatch panics.
struct Words<const N: usize> {
    buf: [[u8; 32]; N],
    len: usize,
}

impl<const N: usize> Words<N> {
    fn new(type_hash: &[u8; 32]) -> Self {
        let mut w = Self {
            buf: [[0; 32]; N],
            len: 0,
        };
        w.bytes(type_hash);
        w
    }

    fn bytes(&mut self, v: &[u8; 32]) {
        self.buf[self.len] = *v;
        self.len += 1;
    }

    fn uint(&mut self, v: u128) {
        self.buf[self.len][16..].copy_from_slice(&v.to_be_bytes());
        self.len += 1;
    }

    /// Network and contract come from the runtime, never from the caller.
    fn destination(&mut self, env: &Env) {
        self.bytes(&env.ledger().network_id().to_array());
        match AddressPayload::from_address(&env.current_contract_address()) {
            Some(AddressPayload::ContractIdHash(id)) => self.bytes(&id.to_array()),
            _ => unreachable!(),
        }
    }

    fn keccak(&self, env: &Env) -> BytesN<32> {
        assert!(self.len == N);
        env.crypto()
            .keccak256(&Bytes::from_slice(env, self.buf.as_flattened()))
            .into()
    }
}

const fn hex(s: &str) -> [u8; 32] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("bad hex"),
        }
    }
    let s = s.as_bytes();
    assert!(s.len() == 64);
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = nibble(s[2 * i]) << 4 | nibble(s[2 * i + 1]);
        i += 1;
    }
    out
}
