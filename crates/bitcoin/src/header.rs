//! Block headers, compact targets and Bitcoin's difficulty rule.

use crate::hash::{H256, Sha256, sha256d};
use crate::u256::U256;

pub const HEADER_LEN: usize = 80;
/// Blocks per difficulty period.
pub const PERIOD: u32 = 2016;
/// Intended seconds per difficulty period.
pub const PERIOD_SECS: u32 = 14 * 24 * 60 * 60;

/// A view over an 80-byte serialized header.
#[derive(Clone, Copy)]
pub struct Header<'a>(pub &'a [u8]);

impl<'a> Header<'a> {
    fn u32_at(&self, at: usize) -> u32 {
        let mut w = [0u8; 4];
        w.copy_from_slice(&self.0[at..at + 4]);
        u32::from_le_bytes(w)
    }
    fn hash_at(&self, at: usize) -> H256 {
        let mut h = [0u8; 32];
        h.copy_from_slice(&self.0[at..at + 32]);
        h
    }
    pub fn prev(&self) -> H256 {
        self.hash_at(4)
    }
    pub fn merkle_root(&self) -> H256 {
        self.hash_at(36)
    }
    pub fn time(&self) -> u32 {
        self.u32_at(68)
    }
    pub fn bits(&self) -> u32 {
        self.u32_at(72)
    }
    pub fn hash<S: Sha256>(&self, s: &S) -> H256 {
        sha256d(s, self.0)
    }
}

/// Decodes the compact target. `None` when negative, overflowing or zero, so a
/// caller can never treat a malformed target as easy.
pub fn target_from_bits(bits: u32) -> Option<U256> {
    let size = bits >> 24;
    let word = bits & 0x007f_ffff;
    if word == 0 || bits & 0x0080_0000 != 0 {
        return None;
    }
    if size > 34 || (word > 0xff && size > 33) || (word > 0xffff && size > 32) {
        return None;
    }
    let w = U256([word as u64, 0, 0, 0]);
    let t = if size <= 3 {
        w.shr(8 * (3 - size))
    } else {
        w.shl(8 * (size - 3))
    };
    if t.is_zero() { None } else { Some(t) }
}

/// Encodes a target the way Bitcoin Core's `GetCompact` does.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the shifts leave three bytes"
)]
pub fn bits_from_target(t: &U256) -> u32 {
    let mut size = t.bits().div_ceil(8);
    let mut word = if size <= 3 {
        (t.0[0] << (8 * (3 - size))) as u32
    } else {
        t.shr(8 * (size - 3)).0[0] as u32
    };
    if word & 0x0080_0000 != 0 {
        word >>= 8;
        size += 1;
    }
    word | (size << 24)
}

/// Expected hashes to find a block at this target: `floor(2^256 / (t + 1))`.
pub fn work(target: &U256) -> U256 {
    let (den, overflow) = target.overflowing_add(&U256::ONE);
    if overflow {
        return U256::ONE;
    }
    let q = U256::MAX.wrapping_sub(target).div(&den);
    q.overflowing_add(&U256::ONE).0
}

/// `bits` of the first block of a period, from the previous period's `bits`
/// and the timestamps of its first and last blocks.
pub fn retarget(
    prev_bits: u32,
    first_time: u32,
    last_time: u32,
    pow_limit_bits: u32,
) -> Option<u32> {
    // A period can end before it began, on paper. That counts as fast.
    let span = last_time
        .saturating_sub(first_time)
        .clamp(PERIOD_SECS / 4, PERIOD_SECS * 4);
    let limit = target_from_bits(pow_limit_bits)?;
    let next = match target_from_bits(prev_bits)?.mul_div_u32(span, PERIOD_SECS) {
        Some(t) if t <= limit => t,
        _ => limit,
    };
    Some(bits_from_target(&next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Native;

    #[test]
    fn genesis_header() {
        let raw = hex::decode("0100000000000000000000000000000000000000000000000000000000000000000000003ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a29ab5f49ffff001d1dac2b7c").unwrap();
        let h = Header(&raw);
        let mut hash = h.hash(&Native);
        hash.reverse();
        assert_eq!(
            hex::encode(hash),
            "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f"
        );
        assert_eq!(h.bits(), 0x1d00ffff);
        // Difficulty 1 is 0x100010001 expected hashes.
        assert_eq!(
            work(&target_from_bits(0x1d00ffff).unwrap()),
            U256([0x1_0001_0001, 0, 0, 0])
        );
    }

    #[test]
    fn compact_round_trip_and_rejections() {
        for bits in [
            0x1d00ffffu32,
            0x1e0377ae,
            0x207fffff,
            0x17020684,
            0x1a0fffff,
            0x1d1518e7,
        ] {
            assert_eq!(bits_from_target(&target_from_bits(bits).unwrap()), bits);
        }
        assert_eq!(target_from_bits(0x1d80ffff), None); // negative
        assert_eq!(target_from_bits(0x23000100), None); // overflow
        assert_eq!(target_from_bits(0x1d000000), None); // zero
    }

    #[test]
    fn mainnet_retargets_reproduce() {
        // First retarget that changed difficulty: height 32256.
        // Period 30240..32255, times 1261130161 and 1262152739.
        assert_eq!(
            retarget(0x1d00ffff, 1261130161, 1262152739, 0x1d00ffff),
            Some(0x1d00d86a)
        );
        // Lower bound: a period faster than a quarter of two weeks clamps to 4x.
        let quarter = retarget(0x1c05a3f4, 1279008237, 1279297671, 0x1d00ffff).unwrap();
        assert_eq!(quarter, 0x1c0168fd);
    }
}
