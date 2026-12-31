//! What guardians sign for a release, as `crates/attestation` builds it, and who signed it.

use crate::{Word, settings::Name, settings::Settings};

const DOMAIN_TYPE: &[u8] = b"EIP712Domain(string name,string version)";
const SOURCE_EVENT_TYPE: &[u8] =
    b"SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)";
const TRANSFER_TYPE: &[u8] = b"TransferAttestation(uint8 action,SourceEvent source,\
    bytes32 destinationNetwork,bytes32 destinationContract,bytes32 asset,uint256 amount,\
    bytes recipient,uint32 guardianSet,uint64 expiry)";
const ASSET_TYPE: &[u8] = b"Asset(bytes32 network,bytes token)";

const RELEASE: u64 = 2;
/// Half of the order of secp256k1, rounded down.
const HALF_ORDER: Word = [
    0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x5d, 0x57, 0x6e, 0x73, 0x57, 0xa4, 0x50, 0x1d, 0xdf, 0xe9, 0x2f, 0x46, 0x68, 0x1b, 0x20, 0xa0,
];

pub fn release(settings: &Settings, vault: &Word, id: &Word, recipient: &Word, units: u64) -> Word {
    let source = keccak(&[
        &keccak(&[SOURCE_EVENT_TYPE]),
        settings.stellar,
        settings.gateway,
        id,
        &word(0),
    ]);
    // The native coin has no contract.
    let asset = keccak(&[&keccak(&[ASSET_TYPE]), settings.network, &keccak(&[])]);
    let transfer = keccak(&[
        &keccak(&[TRANSFER_TYPE, SOURCE_EVENT_TYPE]),
        &word(RELEASE),
        &source,
        settings.network,
        vault,
        &asset,
        &word(units),
        &keccak(&[recipient]),
        // The only set of guardians, and no expiry.
        &word(1),
        &word(u64::MAX),
    ]);
    let domain = keccak(&[
        &keccak(&[DOMAIN_TYPE]),
        &keccak(&[b"toketoke"]),
        &keccak(&[b"1"]),
    ]);
    keccak(&[&[0x19, 0x01], &domain, &transfer])
}

/// Whose signature this is: `r`, `s` and `v`, which is 27 or 28. An `s` in the upper half is no signature.
pub fn signer(digest: &Word, signature: &[u8; 65]) -> Option<Name> {
    let (rs, &[v]) = signature.split_first_chunk::<64>()? else {
        return None;
    };
    if !matches!(v, 27 | 28) || rs[32..] > HALF_ORDER[..] {
        return None;
    }
    let key = recover(digest, v - 27, rs)?;
    keccak(&[&key]).last_chunk::<20>().copied()
}

fn word(n: u64) -> Word {
    let mut word = [0; 32];
    word[24..].copy_from_slice(&n.to_be_bytes());
    word
}

/// Keccak-256 of the parts, one after the other.
fn keccak(parts: &[&[u8]]) -> Word {
    let mut out = [0; 32];
    // SAFETY: the syscall reads the list of slices and writes 32 bytes.
    #[cfg(target_os = "solana")]
    unsafe {
        pinocchio::syscalls::sol_keccak256(
            parts.as_ptr().cast(),
            parts.len() as u64,
            out.as_mut_ptr(),
        );
    }
    #[cfg(not(target_os = "solana"))]
    let _ = (parts, &mut out);
    out
}

pub fn sha256(bytes: &[u8]) -> Word {
    let mut out = [0; 32];
    let parts = [bytes];
    // SAFETY: the syscall reads the list of slices and writes 32 bytes.
    #[cfg(target_os = "solana")]
    unsafe {
        pinocchio::syscalls::sol_sha256(parts.as_ptr().cast(), 1, out.as_mut_ptr());
    }
    #[cfg(not(target_os = "solana"))]
    let _ = (parts, &mut out);
    out
}

fn recover(digest: &Word, id: u8, rs: &[u8; 64]) -> Option<[u8; 64]> {
    let mut key = [0; 64];
    // SAFETY: the syscall reads 32 and 64 bytes and writes 64.
    #[cfg(target_os = "solana")]
    let failed = unsafe {
        pinocchio::syscalls::sol_secp256k1_recover(
            digest.as_ptr(),
            id.into(),
            rs.as_ptr(),
            key.as_mut_ptr(),
        )
    } != 0;
    #[cfg(not(target_os = "solana"))]
    let failed = {
        let _ = (digest, id, rs, &mut key);
        true
    };
    (!failed).then_some(key)
}
