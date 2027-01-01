//! SHA-256 that can stop and go on in another transaction.
//!
//! The runtime hashes too, and for less gas, but it does not give its state away.

use crate::Bytes32;
use sha2::compress256;
use sha2::digest::generic_array::GenericArray;

const START: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hash {
    pub state: [u32; 8],
    pub length: u64,
    /// The bytes after the last whole block, then zeros.
    pub rest: [u8; 64],
}

impl Default for Hash {
    fn default() -> Self {
        Self {
            state: START,
            length: 0,
            rest: [0; 64],
        }
    }
}

impl Hash {
    pub fn update(&mut self, mut bytes: &[u8]) {
        let filled = (self.length % 64) as usize;
        self.length = self.length.wrapping_add(bytes.len() as u64);
        if filled > 0 {
            let (now, later) = bytes.split_at(bytes.len().min(64 - filled));
            self.rest[filled..filled + now.len()].copy_from_slice(now);
            if filled + now.len() < 64 {
                return;
            }
            compress(&mut self.state, &self.rest);
            bytes = later;
        }
        let (blocks, rest) = bytes.as_chunks::<64>();
        for block in blocks {
            compress(&mut self.state, block);
        }
        self.rest = [0; 64];
        self.rest[..rest.len()].copy_from_slice(rest);
    }

    pub fn finish(mut self) -> Bytes32 {
        let filled = (self.length % 64) as usize;
        self.rest[filled] = 0x80;
        if filled >= 56 {
            compress(&mut self.state, &self.rest);
            self.rest = [0; 64];
        }
        self.rest[56..].copy_from_slice(&self.length.wrapping_mul(8).to_be_bytes());
        compress(&mut self.state, &self.rest);
        let mut hash = [0; 32];
        for (to, word) in hash.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *to = word.to_be_bytes();
        }
        hash
    }
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    compress256(
        state,
        core::slice::from_ref(GenericArray::from_slice(block)),
    );
}
