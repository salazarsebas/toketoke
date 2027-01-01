//! The few shapes of XDR that everything else is made of.

use crate::{Bytes32, Malformed, Result};

/// Fails on anything that a strict decoder would not take.
#[derive(Clone)]
pub struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Nothing may follow.
    pub fn end(&self) -> Result<()> {
        demand(self.is_empty())
    }

    pub fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or(Malformed)?;
        self.0 = rest;
        Ok(taken)
    }

    pub fn array<const N: usize>(&mut self) -> Result<&'a [u8; N]> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(Malformed)?;
        self.0 = rest;
        Ok(taken)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.array().map(|b| u32::from_be_bytes(*b))
    }

    pub fn i32(&mut self) -> Result<i32> {
        self.array().map(|b| i32::from_be_bytes(*b))
    }

    pub fn u64(&mut self) -> Result<u64> {
        self.array().map(|b| u64::from_be_bytes(*b))
    }

    pub fn i128(&mut self) -> Result<i128> {
        self.array().map(|b| i128::from_be_bytes(*b))
    }

    pub fn hash(&mut self) -> Result<&'a Bytes32> {
        self.array()
    }

    pub fn flag(&mut self) -> Result<bool> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Malformed),
        }
    }

    /// A number that can only have one value, like the version of a part that has no second one yet.
    pub fn exactly(&mut self, value: u32) -> Result<()> {
        demand(self.u32()? == value)
    }

    /// How many elements follow. Each takes 4 bytes at least, so more than that is a lie and refused before it counts.
    pub fn count(&mut self) -> Result<u32> {
        let count = self.u32()?;
        demand(count as usize <= self.0.len() / 4)?;
        Ok(count)
    }

    /// Bytes of any length up to `most`, filled up with zeros to a multiple of 4.
    pub fn opaque(&mut self, most: usize) -> Result<&'a [u8]> {
        let length = self.u32()? as usize;
        demand(length <= most)?;
        let bytes = self.take(length)?;
        let padding = self.take(length.wrapping_neg() % 4)?;
        demand(padding.iter().all(|b| *b == 0))?;
        Ok(bytes)
    }

    /// `AccountID` and `NodeID`: a key with its type, of which there is one.
    pub fn account(&mut self) -> Result<&'a Bytes32> {
        self.exactly(0)?;
        self.hash()
    }

    pub fn asset(&mut self) -> Result<()> {
        match self.u32()? {
            0 => return Ok(()),
            1 => self.take(4)?,
            2 => self.take(12)?,
            _ => return Err(Malformed),
        };
        self.account().map(drop)
    }
}

pub fn demand(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Malformed) }
}
