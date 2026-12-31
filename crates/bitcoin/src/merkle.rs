//! Merkle branches that a 64-byte transaction cannot abuse.
//!
//! Bitcoin hashes inner nodes and transactions the same way, so a mined
//! transaction of exactly 64 bytes can be read as an inner node and used to
//! "prove" a transaction that was never mined (CVE-2017-12842). BIP 54 would
//! outlaw 64-byte transactions but is not active on mainnet.
//!
//! The defence here is the third workaround in BIP 54's footnotes: every
//! sibling is supplied as the *single* SHA-256 of its preimage and hashed once
//! more on chain. The attack needs a sibling made of chosen transaction bytes,
//! and nobody can produce a SHA-256 preimage for those. The branch stays 32
//! bytes per level and needs no coinbase, no second proof and no stored state.

use crate::hash::{H256, Sha256, node};

/// Folds `siblings` (single-SHA-256 form, 32 bytes each, leaf to root) onto
/// `txid`. `None` if the length is not a multiple of 32 or `index` names a leaf
/// outside a tree of that depth.
pub fn root_from_half_hashed<S: Sha256>(
    s: &S,
    txid: &H256,
    index: u32,
    siblings: &[u8],
) -> Option<H256> {
    fold(s, txid, index, siblings, true)
}

/// The same fold with siblings in the usual double-hashed form. Exposed to
/// measure the cost of the defence and to show the attack; do not use it to
/// accept a deposit.
pub fn root_from_plain<S: Sha256>(s: &S, txid: &H256, index: u32, siblings: &[u8]) -> Option<H256> {
    fold(s, txid, index, siblings, false)
}

fn fold<S: Sha256>(
    s: &S,
    txid: &H256,
    mut index: u32,
    siblings: &[u8],
    half: bool,
) -> Option<H256> {
    let depth = siblings.len() / 32;
    if !siblings.len().is_multiple_of(32) || depth > 24 || index >> depth != 0 {
        return None;
    }
    let mut cur = *txid;
    for sib in siblings.as_chunks::<32>().0 {
        let sib = if half { s.sha256(sib) } else { *sib };
        cur = if index & 1 == 1 {
            node(s, &sib, &cur)
        } else {
            node(s, &cur, &sib)
        };
        index >>= 1;
    }
    Some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::{Native, sha256d};
    use std::vec::Vec;

    /// The attack on a verifier that takes plain siblings, and its failure
    /// against half-hashed ones. The 64-byte "transaction" is synthetic: the
    /// real attack also has to make it consensus valid, which costs grinding,
    /// not a different code path.
    #[test]
    fn a_64_byte_leaf_forges_a_plain_proof_but_not_a_half_hashed_one() {
        let fake_tx = b"a transaction that was never mined and pays the vault";
        let fake_txid = sha256d(&Native, fake_tx);
        // Mined 64-byte transaction: chosen left half, right half = fake txid.
        let mut t = [0u8; 64];
        t[..5].copy_from_slice(&[2, 0, 0, 0, 1]);
        t[5..32].copy_from_slice(&[0xab; 27]);
        t[32..].copy_from_slice(&fake_txid);
        let coinbase = sha256d(&Native, b"coinbase");
        let root = node(&Native, &coinbase, &sha256d(&Native, &t));

        // Branch for the fake transaction, one level deeper than the tree.
        let mut plain: Vec<u8> = t[..32].to_vec();
        plain.extend_from_slice(&coinbase);
        // Index bits, leaf upwards: right child, then right child.
        assert_eq!(
            root_from_plain(&Native, &fake_txid, 0b11, &plain),
            Some(root)
        );

        // Half-hashed form: the prover would need x with SHA256(x) = t[..32].
        // Passing the bytes themselves no longer folds to the root.
        let mut half: Vec<u8> = t[..32].to_vec();
        half.extend_from_slice(&Native.sha256(b"coinbase"));
        assert_ne!(
            root_from_half_hashed(&Native, &fake_txid, 0b11, &half),
            Some(root)
        );

        // An honest proof of the real leaf still works in half-hashed form.
        let honest = Native.sha256(b"coinbase");
        assert_eq!(
            root_from_half_hashed(&Native, &sha256d(&Native, &t), 1, &honest),
            Some(root)
        );
    }

    #[test]
    fn index_must_fit_the_branch() {
        let l = [1u8; 32];
        assert_eq!(root_from_plain(&Native, &l, 1, &[]), None);
        assert_eq!(root_from_plain(&Native, &l, 2, &[0u8; 32]), None);
        assert_eq!(root_from_plain(&Native, &l, 0, &[0u8; 31]), None);
        assert_eq!(root_from_plain(&Native, &l, 0, &[]), Some(l));
    }
}
