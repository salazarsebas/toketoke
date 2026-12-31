//! Fixed-capacity byte buffer. Overflowing it is a programming error and traps.

pub struct Buf<const N: usize> {
    data: [u8; N],
    len: usize,
}

impl<const N: usize> Buf<N> {
    pub const fn new() -> Self {
        Buf {
            data: [0; N],
            len: 0,
        }
    }

    pub fn push(&mut self, b: u8) -> &mut Self {
        self.data[self.len] = b;
        self.len += 1;
        self
    }

    pub fn put(&mut self, bytes: &[u8]) -> &mut Self {
        self.data[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        self
    }

    /// Appends a Bitcoin CompactSize integer.
    #[expect(clippy::cast_possible_truncation, reason = "each arm bounds the value")]
    pub fn compact_size(&mut self, n: usize) -> &mut Self {
        match n {
            0..=0xfc => self.push(n as u8),
            0xfd..=0xffff => self.push(0xfd).put(&(n as u16).to_le_bytes()),
            _ => self.push(0xfe).put(&(n as u32).to_le_bytes()),
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> Default for Buf<N> {
    fn default() -> Self {
        Self::new()
    }
}
