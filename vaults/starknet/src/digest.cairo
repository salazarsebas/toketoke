//! What guardians sign: the message of `crates/attestation`, EIP-712, and the guardians themselves
//! as bytes.

use core::integer::u128_byte_reverse;
use core::keccak::compute_keccak_byte_array;
use starknet::EthAddress;
use crate::vault::Guardians;

const DOMAIN_SEPARATOR: u256 = 0x3d5732ae00845f5901fa0961a5e4c2c4f88e594f4ed0d5d5800c89e2790e0f05;
const SOURCE_EVENT_TYPE: u256 = 0x7e495be2c81e72bb67a9f41b762c63c3af9e922f652e18a4a9064a4e1cc96b6f;
const TRANSFER_TYPE: u256 = 0x5af9eafe2a7bf5eb34fddc1dc7e2ba6d3437814d54986e2834aa0d8b0f025766;
const ASSET_TYPE: u256 = 0x55d235f40181648426de6f35eba278424a6399b7e3c78e3ab9c4a73da380313a;

const RELEASE: u256 = 2;
const NEVER: u256 = 0xffffffffffffffff;

/// Everything that guardians sign but a release. Each is good for a few days only.
#[derive(Drop, Copy, PartialEq)]
pub enum Action {
    Sweep,
    Propose,
    Accept,
    Recover,
}

#[derive(Drop, Copy)]
pub struct Release {
    pub stellar: u256,
    pub gateway: u256,
    pub network: u256,
    pub vault: u256,
    pub coin: u256,
    pub id: u256,
    pub recipient: u256,
    pub units: u128,
    pub guardian_set: u32,
}

#[derive(Drop, Copy)]
pub struct Order {
    pub action: Action,
    pub network: u256,
    pub vault: u256,
    pub coin: u256,
    pub id: u256,
    pub guardian_set: u32,
    pub expiry: u64,
}

pub fn release_digest(release: Release) -> u256 {
    let Release {
        stellar, gateway, network, vault, coin, id, recipient, units, guardian_set,
    } = release;
    let source = hash([SOURCE_EVENT_TYPE, stellar, gateway, id, 0].span());
    let asset = hash([ASSET_TYPE, network, hash([coin].span())].span());
    typed(
        [
            TRANSFER_TYPE, RELEASE, source, network, vault, asset, units.into(),
            hash([recipient].span()), guardian_set.into(), NEVER,
        ]
            .span(),
    )
}

/// From the vault to itself, of nothing to nobody.
pub fn order_digest(order: Order) -> u256 {
    let Order { action, network, vault, coin, id, guardian_set, expiry } = order;
    let action = match action {
        Action::Sweep => 3,
        Action::Propose => 4,
        Action::Accept => 5,
        Action::Recover => 6,
    };
    let source = hash([SOURCE_EVENT_TYPE, network, vault, id, 0].span());
    let asset = hash([ASSET_TYPE, network, hash([coin].span())].span());
    typed(
        [
            TRANSFER_TYPE, action, source, network, vault, asset, 0, hash([].span()),
            guardian_set.into(), expiry.into(),
        ]
            .span(),
    )
}

/// What a deposit address is made from: today's commit and the address that gets a refund.
pub fn commit(inner: u256, refund: u256) -> u256 {
    hash([inner, refund].span())
}

/// The three quorums, the three sizes, and 20 bytes for each name.
pub fn groups_hash(guardians: @Guardians) -> u256 {
    let groups = [guardians.operators, guardians.cosigners, guardians.recovery].span();
    let mut bytes: ByteArray = "";
    bytes.append_byte((*guardians.operator_quorum).try_into().unwrap());
    bytes.append_byte((*guardians.cosigner_quorum).try_into().unwrap());
    bytes.append_byte((*guardians.recovery_quorum).try_into().unwrap());
    for group in groups {
        bytes.append_byte((*group).len().try_into().unwrap());
    }
    for group in groups {
        for name in (*group).span() {
            let name: EthAddress = *name;
            bytes.append_word(name.into(), 20);
        }
    }
    keccak(@bytes)
}

fn typed(words: Span<u256>) -> u256 {
    let mut bytes: ByteArray = "";
    bytes.append_word(0x1901, 2);
    append(ref bytes, DOMAIN_SEPARATOR);
    append(ref bytes, hash(words));
    keccak(@bytes)
}

/// Keccak-256 of the words, each as 32 big-endian bytes.
fn hash(words: Span<u256>) -> u256 {
    let mut bytes: ByteArray = "";
    for word in words {
        append(ref bytes, *word);
    }
    keccak(@bytes)
}

fn append(ref bytes: ByteArray, word: u256) {
    bytes.append_word(word.high.into(), 16);
    bytes.append_word(word.low.into(), 16);
}

fn keccak(bytes: @ByteArray) -> u256 {
    // The core library reads the 32 bytes of the hash as a little-endian number.
    let hash = compute_keccak_byte_array(bytes);
    u256 { low: u128_byte_reverse(hash.high), high: u128_byte_reverse(hash.low) }
}
