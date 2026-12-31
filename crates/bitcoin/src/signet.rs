//! BIP 325 block signatures.
//!
//! A signet header carries almost no proof of work, so a light client that
//! only checks work accepts blocks anybody can mine on a laptop. What makes a
//! signet block real is a signature inside its coinbase. It covers the version,
//! previous hash, time and a Merkle root computed with the signature itself
//! blanked out, so the coinbase and its Merkle branch are enough to check it.

use crate::buf::Buf;
use crate::hash::{H256, Sha256, sha256d};
use crate::header::Header;
use crate::merkle::root_from_plain;
use crate::u256::U256;

/// Order of the secp256k1 group.
const N: U256 = U256([
    0xBFD2_5E8C_D036_4141,
    0xBAAE_DCE6_AF48_A03B,
    0xFFFF_FFFF_FFFF_FFFE,
    0xFFFF_FFFF_FFFF_FFFF,
]);

/// Challenge of the default public signet: a bare 1-of-2 multisig.
pub const DEFAULT_CHALLENGE: [u8; 71] = [
    0x51, 0x21, 0x03, 0xad, 0x5e, 0x0e, 0xda, 0xd1, 0x8c, 0xb1, 0xf0, 0xfc, 0x0d, 0x28, 0xa3, 0xd4,
    0xf1, 0xf3, 0xe4, 0x45, 0x64, 0x03, 0x37, 0x48, 0x9a, 0xbb, 0x10, 0x40, 0x4f, 0x2d, 0x1e, 0x08,
    0x6b, 0xe4, 0x30, 0x21, 0x03, 0x59, 0xef, 0x50, 0x21, 0x96, 0x4f, 0xe2, 0x2d, 0x6f, 0x8e, 0x05,
    0xb2, 0x46, 0x3c, 0x95, 0x40, 0xce, 0x96, 0x88, 0x3f, 0xe3, 0xb2, 0x78, 0x76, 0x0f, 0x04, 0x8f,
    0x51, 0x89, 0xf2, 0xe6, 0xc4, 0x52, 0xae,
];
const HEADER: [u8; 4] = [0xec, 0xc7, 0xda, 0xa2];
const WITNESS_COMMITMENT: [u8; 6] = [0x6a, 0x24, 0xaa, 0x21, 0xa9, 0xed];
/// Largest coinbase accepted, non-witness serialization.
pub const MAX_COINBASE: usize = 2048;

/// What has to be checked with ECDSA: `signature` (r || s, low s) over `digest`.
#[derive(Debug, PartialEq, Eq)]
pub struct BlockSignature {
    pub digest: H256,
    pub signature: [u8; 64],
    /// The original `s` was high, so the recovery id found off chain flips.
    pub negated: bool,
}

/// Checks that `coinbase` is transaction 0 of the block (`siblings` in the
/// plain double-hashed form, since a coinbase fixes its own depth) and extracts
/// the signature and the digest it signs. `None` on any mismatch. The caller
/// recovers the key and compares it with the two keys of the challenge.
pub fn block_signature<S: Sha256>(
    h: &S,
    header: &Header,
    coinbase: &[u8],
    siblings: &[u8],
    challenge: &[u8],
) -> Option<BlockSignature> {
    let len = coinbase.len();
    // One input with a null previous output. This shape cannot be an inner node.
    if !(65..=MAX_COINBASE).contains(&len)
        || coinbase[4] != 1
        || coinbase[5..37] != [0u8; 32]
        || coinbase[37..41] != [0xff; 4]
    {
        return None;
    }
    if root_from_plain(h, &sha256d(h, coinbase), 0, siblings)? != header.merkle_root() {
        return None;
    }

    // Locate the last output that carries the witness commitment.
    let mut at = 41 + 1 + coinbase[41] as usize + 4;
    if coinbase[41] > 100 {
        return None;
    }
    let outputs = *coinbase.get(at)?;
    if outputs == 0 || outputs > 0xfc {
        return None;
    }
    at += 1;
    let mut found: Option<(usize, usize, usize)> = None; // (length prefix, script start, script end)
    for _ in 0..outputs {
        let prefix = at + 8;
        let (n, start) = match *coinbase.get(prefix)? {
            n @ 0..=0xfc => (n as usize, prefix + 1),
            0xfd => (
                u16::from_le_bytes([*coinbase.get(prefix + 1)?, *coinbase.get(prefix + 2)?])
                    as usize,
                prefix + 3,
            ),
            _ => return None,
        };
        let end = start + n;
        let script = coinbase.get(start..end)?;
        if n >= 38 && script[..6] == WITNESS_COMMITMENT {
            found = Some((prefix, start, end));
        }
        at = end;
    }
    if at + 4 != len {
        return None;
    }
    let (prefix, start, end) = found?;

    // The signature push follows the 38-byte commitment. Anything else after it
    // is copied through, as BIP 325 requires.
    let script = &coinbase[start..end];
    let mut p = 38;
    let (push, data, after) = loop {
        let op = *script.get(p)?;
        let (n, d) = match op {
            1..=75 => (op as usize, p + 1),
            76 => (*script.get(p + 1)? as usize, p + 2),
            _ => return None,
        };
        let body = script.get(d..d + n)?;
        if n > 4 && body[..4] == HEADER {
            break (p, d, d + n);
        }
        p = d + n;
    };
    let solution = &script[data + 4..after];

    // scriptSig is `OP_0 <DER signature with hash type>`, then an empty witness.
    let sig_len = *solution.first()? as usize;
    if solution.len() != sig_len + 2 || solution[sig_len + 1] != 0 || sig_len < 3 {
        return None;
    }
    let script_sig = &solution[1..1 + sig_len];
    if script_sig[0] != 0 || script_sig[1] as usize != sig_len - 2 {
        return None;
    }
    let der = &script_sig[2..];
    if *der.last()? != 1 {
        return None; // SIGHASH_ALL only
    }
    let (signature, negated) = parse_der(&der[..der.len() - 1])?;

    // Coinbase with the solution blanked: same bytes, signature push reduced to
    // the four-byte header.
    let new_script_len = script.len() - (after - push) + 5;
    let mut m = Buf::<{ MAX_COINBASE + 8 }>::new();
    m.put(&coinbase[..prefix])
        .compact_size(new_script_len)
        .put(&script[..push])
        .push(4)
        .put(&HEADER)
        .put(&script[after..])
        .put(&coinbase[end..]);
    let signet_root = root_from_plain(h, &sha256d(h, m.as_slice()), 0, siblings)?;

    // to_spend: one null input whose scriptSig pushes the block data.
    let mut t = Buf::<256>::new();
    t.put(&[0; 4])
        .push(1)
        .put(&[0; 32])
        .put(&[0xff; 4])
        .push(74)
        .push(0)
        .push(72);
    t.put(&header.0[..36])
        .put(&signet_root)
        .put(&header.0[68..72]);
    t.put(&[0; 4])
        .push(1)
        .put(&[0; 8])
        .compact_size(challenge.len())
        .put(challenge)
        .put(&[0; 4]);
    let to_spend = sha256d(h, t.as_slice());

    // Legacy SIGHASH_ALL preimage of to_sign.
    let mut t = Buf::<256>::new();
    t.put(&[0; 4])
        .push(1)
        .put(&to_spend)
        .put(&[0; 4])
        .compact_size(challenge.len())
        .put(challenge)
        .put(&[0; 4]);
    t.push(1)
        .put(&[0; 8])
        .push(1)
        .push(0x6a)
        .put(&[0; 4])
        .put(&[1, 0, 0, 0]);
    Some(BlockSignature {
        digest: sha256d(h, t.as_slice()),
        signature,
        negated,
    })
}

/// Whether the recovered uncompressed key is one of the keys of a bare
/// 1-of-2 challenge.
pub fn signer_allowed(point: &[u8; 65], challenge: &[u8]) -> bool {
    let mut key = [0u8; 33];
    key[0] = 2 + (point[64] & 1);
    key[1..].copy_from_slice(&point[1..33]);
    challenge.len() == 71 && (challenge[2..35] == key || challenge[36..69] == key)
}

/// Strict DER `SEQUENCE { INTEGER r, INTEGER s }` to `r || s` with `s` low.
fn parse_der(d: &[u8]) -> Option<([u8; 64], bool)> {
    if d.len() < 8 || d[0] != 0x30 || d[1] as usize != d.len() - 2 {
        return None;
    }
    let mut out = [0u8; 64];
    let mut at = 2;
    for half in out.as_chunks_mut::<32>().0 {
        if *d.get(at)? != 2 {
            return None;
        }
        let n = *d.get(at + 1)? as usize;
        let mut v = d.get(at + 2..at + 2 + n)?;
        if v.is_empty() || v[0] & 0x80 != 0 {
            return None;
        }
        while v.len() > 1 && v[0] == 0 {
            v = &v[1..];
        }
        if v.len() > 32 {
            return None;
        }
        half[32 - v.len()..].copy_from_slice(v);
        at += 2 + n;
    }
    if at != d.len() {
        return None;
    }
    let mut sb = [0u8; 32];
    sb.copy_from_slice(&out[32..]);
    let s = U256::from_be_bytes(&sb);
    let neg = if s.is_zero() { s } else { N.wrapping_sub(&s) };
    let negated = neg < s;
    if negated {
        out[32..].copy_from_slice(&neg.to_be_bytes());
    }
    Some((out, negated))
}
