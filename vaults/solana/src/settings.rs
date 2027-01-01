//! The settings of a vault, as they are sent, hashed and stored:
//! network, Stellar network and gateway (32 bytes each), then minimum, maximum, burst, per day, quiet and delay (u64,
//! little-endian). They stay. The groups come after them and can change:
//! the three quorums and the three counts (one byte each), then the names of the operators, of the co-signers and of
//! the recovery holders.

use crate::{LAMPORTS_PER_UNIT, Word, digest};

pub type Name = [u8; 20];

/// Names of the three groups together, and signatures under one message. A proposal carries the names of the new groups
/// and the signatures of the current ones, and both have to fit into one transaction for every pair of groups, or a
/// vault could get guardians that nobody can replace.
const NAMES_MAX: usize = 18;
const SIGNATURES_MAX: usize = 9;

/// Bytes of the settings that stay, and of the largest groups.
pub const FIXED: usize = 3 * 32 + 6 * 8;
pub const GROUPS_MAX: usize = 6 + 20 * NAMES_MAX;

#[derive(Clone, Copy)]
pub struct Group<'a> {
    pub names: &'a [Name],
    pub quorum: usize,
}

pub struct Groups<'a> {
    /// As they came, which is what their hash is made of.
    pub bytes: &'a [u8],
    pub operators: Group<'a>,
    pub cosigners: Group<'a>,
    pub recovery: Group<'a>,
}

impl<'a> Groups<'a> {
    /// The groups at the start of `bytes`, and what follows them. `None` for groups that no vault may have.
    pub fn parse(bytes: &'a [u8]) -> Option<(Self, &'a [u8])> {
        let (head, names) = bytes.split_first_chunk::<6>()?;
        let [quorums @ .., operators, cosigners, recovery] = head.map(usize::from);
        let length = 20 * (operators + cosigners + recovery);
        let (names, rest) = names.split_at_checked(length)?;
        let (names, _) = names.as_chunks::<20>();
        let (first, names) = names.split_at(operators);
        let (second, third) = names.split_at(cosigners);
        let group = |names, quorum| Group { names, quorum };
        let groups = Self {
            bytes: &bytes[..head.len() + length],
            operators: group(first, quorums[0]),
            cosigners: group(second, quorums[1]),
            recovery: group(third, quorums[2]),
        };
        groups.hold().then_some((groups, rest))
    }

    pub fn hash(&self) -> Word {
        digest::keccak(&[self.bytes])
    }

    fn hold(&self) -> bool {
        let group = |group: &Group| {
            group.quorum * 2 > group.names.len()
                && group.quorum <= group.names.len()
                && group.names.is_sorted_by(|a, b| a < b)
        };
        let apart = |a: &Group, b: &Group| !a.names.iter().any(|name| b.names.contains(name));
        // With at least one name in each, no group has more than the 16 that a bitmap has bits for.
        self.bytes.len() <= GROUPS_MAX
            && group(&self.operators)
            && group(&self.cosigners)
            && group(&self.recovery)
            && self.operators.quorum + self.cosigners.quorum <= SIGNATURES_MAX
            && self.recovery.quorum <= SIGNATURES_MAX
            && apart(&self.operators, &self.cosigners)
            && apart(&self.operators, &self.recovery)
            && apart(&self.cosigners, &self.recovery)
    }
}

pub struct Settings<'a> {
    pub network: &'a Word,
    pub stellar: &'a Word,
    pub gateway: &'a Word,
    pub minimum: u64,
    pub maximum: u64,
    pub burst: u64,
    pub per_day: u64,
    /// Seconds without a sign of the guardians after which the recovery holders may name others.
    pub quiet: u64,
    /// Seconds until those can take over.
    pub delay: u64,
}

impl<'a> Settings<'a> {
    /// The settings at the start of `bytes`, and what follows them. `None` for settings that no vault may have.
    pub fn parse(bytes: &'a [u8]) -> Option<(Self, &'a [u8])> {
        let (network, bytes) = bytes.split_first_chunk::<32>()?;
        let (stellar, bytes) = bytes.split_first_chunk::<32>()?;
        let (gateway, mut bytes) = bytes.split_first_chunk::<32>()?;
        let mut number = || {
            let (number, rest) = bytes.split_first_chunk::<8>()?;
            bytes = rest;
            Some(u64::from_le_bytes(*number))
        };
        let settings = Self {
            network,
            stellar,
            gateway,
            minimum: number()?,
            maximum: number()?,
            burst: number()?,
            per_day: number()?,
            quiet: number()?,
            delay: number()?,
        };
        settings.hold().then_some((settings, bytes))
    }

    fn hold(&self) -> bool {
        self.minimum > 0
            && self.maximum / 2 >= self.minimum
            && self.burst >= self.maximum
            && self.burst <= u64::MAX / LAMPORTS_PER_UNIT
            && self.per_day > 0
            && self.quiet > 0
            && self.delay > 0
    }
}
