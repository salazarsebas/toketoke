//! Strict parser for a transaction in its non-witness serialization.

use crate::hash::H256;

const PARSED: &str = "parse went over it";

/// A parsed transaction. Offsets point into the original bytes.
pub struct Tx<'a> {
    raw: &'a [u8],
    inputs_at: usize,
    pub input_count: u32,
    outputs_at: usize,
    pub output_count: u32,
}

fn compact(raw: &[u8], at: usize) -> Option<(u32, usize)> {
    let first = *raw.get(at)?;
    match first {
        0..=0xfc => Some((first as u32, at + 1)),
        0xfd => {
            let b = raw.get(at + 1..at + 3)?;
            let n = u16::from_le_bytes([b[0], b[1]]) as u32;
            if n < 0xfd {
                return None;
            }
            Some((n, at + 3))
        }
        0xfe => {
            let b = raw.get(at + 1..at + 5)?;
            let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if n <= 0xffff {
                return None;
            }
            Some((n, at + 5))
        }
        _ => None,
    }
}

impl<'a> Tx<'a> {
    /// Parses `raw`. `None` unless every byte is accounted for and there is at
    /// least one input and one output. A serialization with witness data has a
    /// zero input count here and is refused.
    ///
    /// A Merkle inner node is 64 bytes and could be passed off as a transaction
    /// of that size. The caller must rely on something such a transaction cannot
    /// fake: a 34-byte output script does not fit in it, and a chosen previous
    /// output takes 288 bits of grinding. Refusing the size outright would be
    /// worse, because a real 64-byte theft could then never be proven.
    pub fn parse(raw: &'a [u8]) -> Option<Self> {
        let (input_count, mut at) = compact(raw, 4)?;
        if input_count == 0 {
            return None;
        }
        let inputs_at = at;
        for _ in 0..input_count {
            let (script, next) = compact(raw, at.checked_add(36)?)?;
            at = next.checked_add(script as usize)?.checked_add(4)?;
            if at > raw.len() {
                return None;
            }
        }
        let (output_count, next) = compact(raw, at)?;
        if output_count == 0 {
            return None;
        }
        let outputs_at = next;
        at = next;
        for _ in 0..output_count {
            let (script, next) = compact(raw, at.checked_add(8)?)?;
            at = next.checked_add(script as usize)?;
            if at > raw.len() {
                return None;
            }
        }
        if at + 4 != raw.len() {
            return None;
        }
        Some(Tx {
            raw,
            inputs_at,
            input_count,
            outputs_at,
            output_count,
        })
    }

    /// Calls `f(index, previous txid, previous output index)` for every input.
    pub fn for_each_input(&self, mut f: impl FnMut(u32, &H256, u32)) {
        let mut at = self.inputs_at;
        for i in 0..self.input_count {
            let mut txid = [0u8; 32];
            txid.copy_from_slice(&self.raw[at..at + 32]);
            let mut n = [0u8; 4];
            n.copy_from_slice(&self.raw[at + 32..at + 36]);
            f(i, &txid, u32::from_le_bytes(n));
            let (script, next) = compact(self.raw, at + 36).expect(PARSED);
            at = next + script as usize + 4;
        }
    }

    /// Calls `f(index, value in satoshis, scriptPubKey)` for every output.
    pub fn for_each_output(&self, mut f: impl FnMut(u32, u64, &'a [u8])) {
        let mut at = self.outputs_at;
        for i in 0..self.output_count {
            let mut v = [0u8; 8];
            v.copy_from_slice(&self.raw[at..at + 8]);
            let (script, next) = compact(self.raw, at + 8).expect(PARSED);
            f(
                i,
                u64::from_le_bytes(v),
                &self.raw[next..next + script as usize],
            );
            at = next + script as usize;
        }
    }

    pub fn output(&self, vout: u32) -> Option<(u64, &'a [u8])> {
        let mut found = None;
        self.for_each_output(|i, v, s| {
            if i == vout {
                found = Some((v, s));
            }
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_genesis_coinbase_and_rejects_damage() {
        let raw = hex::decode("01000000010000000000000000000000000000000000000000000000000000000000000000ffffffff4d04ffff001d0104455468652054696d65732030332f4a616e2f32303039204368616e63656c6c6f72206f6e206272696e6b206f66207365636f6e64206261696c6f757420666f722062616e6b73ffffffff0100f2052a01000000434104678afdb0fe5548271967f1a67130b7105cd6a828e03909a67962e0ea1f61deb649f6bc3f4cef38c4f35504e51ec112de5c384df7ba0b8d578a4c702b6bf11d5fac00000000").unwrap();
        let t = Tx::parse(&raw).unwrap();
        assert_eq!((t.input_count, t.output_count), (1, 1));
        let (v, s) = t.output(0).unwrap();
        assert_eq!(v, 50 * 100_000_000);
        assert_eq!(s.len(), 67);
        assert!(t.output(1).is_none());
        t.for_each_input(|_, id, n| {
            assert_eq!(*id, [0u8; 32]);
            assert_eq!(n, u32::MAX);
        });
        for cut in 0..raw.len() {
            assert!(Tx::parse(&raw[..cut]).is_none());
        }
        let mut longer = raw.clone();
        longer.push(0);
        assert!(Tx::parse(&longer).is_none());
    }
}
