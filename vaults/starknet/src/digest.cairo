//! What guardians sign to have the vault pay: the message of `crates/attestation`, EIP-712.

use core::integer::u128_byte_reverse;
use core::keccak::compute_keccak_byte_array;

const DOMAIN_SEPARATOR: u256 = 0x3d5732ae00845f5901fa0961a5e4c2c4f88e594f4ed0d5d5800c89e2790e0f05;
const SOURCE_EVENT_TYPE: u256 = 0x7e495be2c81e72bb67a9f41b762c63c3af9e922f652e18a4a9064a4e1cc96b6f;
const TRANSFER_TYPE: u256 = 0x5af9eafe2a7bf5eb34fddc1dc7e2ba6d3437814d54986e2834aa0d8b0f025766;
const ASSET_TYPE: u256 = 0x55d235f40181648426de6f35eba278424a6399b7e3c78e3ab9c4a73da380313a;

const RELEASE: u256 = 2;
/// The keys of a vault are fixed, so it only ever has this set.
const ONLY_SET: u256 = 1;
const NEVER: u256 = 0xffffffffffffffff;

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
}

pub fn release_digest(release: Release) -> u256 {
    let Release { stellar, gateway, network, vault, coin, id, recipient, units } = release;
    let source = hash([SOURCE_EVENT_TYPE, stellar, gateway, id, 0].span());
    let asset = hash([ASSET_TYPE, network, hash([coin].span())].span());
    let message = hash(
        [
            TRANSFER_TYPE, RELEASE, source, network, vault, asset, units.into(),
            hash([recipient].span()), ONLY_SET, NEVER,
        ]
            .span(),
    );
    let mut bytes: ByteArray = "";
    bytes.append_word(0x1901, 2);
    append(ref bytes, DOMAIN_SEPARATOR);
    append(ref bytes, message);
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
