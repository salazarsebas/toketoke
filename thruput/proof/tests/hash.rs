#![allow(clippy::unwrap_used)]

mod common;

use common::{LARGE, sha256};
use toketoke_stellar_proof::hash::Hash;

#[test]
fn stopping_anywhere_changes_nothing() {
    for length in 0..260 {
        let bytes = &LARGE.set[..length];
        for cut in 0..=length {
            let mut hash = Hash::default();
            hash.update(&bytes[..cut]);
            hash.update(&bytes[cut..]);
            assert_eq!(hash.finish(), sha256(bytes), "{length} bytes cut at {cut}");
        }
    }
}

#[test]
fn many_pieces_make_the_same_hash() {
    for size in [1, 63, 64, 65, 127, 4096, 40_001] {
        let mut hash = Hash::default();
        LARGE.set.chunks(size).for_each(|piece| hash.update(piece));
        assert_eq!(hash.length, LARGE.set.len() as u64);
        assert_eq!(hash.finish(), sha256(LARGE.set));
    }
}
