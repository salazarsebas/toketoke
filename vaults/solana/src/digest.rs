//! What guardians sign, as `crates/attestation` builds it, and who signed it.

use crate::{Word, settings::Name, settings::Settings};

const DOMAIN_TYPE: &[u8] = b"EIP712Domain(string name,string version)";
const SOURCE_EVENT_TYPE: &[u8] =
    b"SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)";
const TRANSFER_TYPE: &[u8] = b"TransferAttestation(uint8 action,SourceEvent source,\
    bytes32 destinationNetwork,bytes32 destinationContract,bytes32 asset,uint256 amount,\
    bytes recipient,uint32 guardianSet,uint64 expiry)";
const ASSET_TYPE: &[u8] = b"Asset(bytes32 network,bytes token)";

/// The actions that leave the vault its coins. Their messages come from the vault and go to it.
#[derive(Clone, Copy)]
pub enum Action {
    Sweep = 3,
    Propose = 4,
    Accept = 5,
    Recover = 6,
}

const RELEASE: u64 = 2;
/// Half of the order of secp256k1, rounded down.
const HALF_ORDER: Word = [
    0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x5d, 0x57, 0x6e, 0x73, 0x57, 0xa4, 0x50, 0x1d, 0xdf, 0xe9, 0x2f, 0x46, 0x68, 0x1b, 0x20, 0xa0,
];

/// What a message says apart from who the vault is.
struct Transfer<'a> {
    action: u64,
    /// Network, emitter and id.
    source: [&'a Word; 3],
    units: u64,
    recipient: &'a [u8],
    set: u32,
    expiry: u64,
}

pub fn release(
    settings: &Settings,
    vault: &Word,
    set: u32,
    id: &Word,
    recipient: &Word,
    units: u64,
) -> Word {
    let transfer = Transfer {
        action: RELEASE,
        source: [settings.stellar, settings.gateway, id],
        units,
        recipient,
        set,
        // Coins that were burned on Stellar are owed for good.
        expiry: u64::MAX,
    };
    digest(settings, vault, &transfer)
}

/// `id` is the commit of a sweep, and the hash of the new groups for the others.
pub fn own(
    settings: &Settings,
    vault: &Word,
    action: Action,
    set: u32,
    id: &Word,
    expiry: u64,
) -> Word {
    let transfer = Transfer {
        action: action as u64,
        source: [settings.network, vault, id],
        units: 0,
        recipient: &[],
        set,
        expiry,
    };
    digest(settings, vault, &transfer)
}

fn digest(settings: &Settings, vault: &Word, transfer: &Transfer) -> Word {
    let [network, emitter, id] = transfer.source;
    let source = keccak(&[
        &keccak(&[SOURCE_EVENT_TYPE]),
        network,
        emitter,
        id,
        &word(0),
    ]);
    // The native coin has no contract.
    let asset = keccak(&[&keccak(&[ASSET_TYPE]), settings.network, &keccak(&[])]);
    let transfer = keccak(&[
        &keccak(&[TRANSFER_TYPE, SOURCE_EVENT_TYPE]),
        &word(transfer.action),
        &source,
        settings.network,
        vault,
        &asset,
        &word(transfer.units),
        &keccak(&[transfer.recipient]),
        &word(transfer.set.into()),
        &word(transfer.expiry),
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
pub fn keccak(parts: &[&[u8]]) -> Word {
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
