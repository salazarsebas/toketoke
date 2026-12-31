//! The settings of a vault, as they are sent, hashed and stored:
//! network, Stellar network and gateway (32 bytes each), minimum, maximum, burst and per day (u64, little-endian),
//! the two quorums and the two counts (one byte each), then the names of the operators and of the co-signers.

use crate::{LAMPORTS_PER_UNIT, Word};

pub type Name = [u8; 20];

/// Bits of a bitmap in a release.
pub const GROUPS_MAX: usize = 16;
/// More signatures than this do not fit into one transaction.
const SIGNATURES_MAX: usize = 12;

#[derive(Clone, Copy)]
pub struct Group<'a> {
    pub names: &'a [Name],
    pub quorum: usize,
}

pub struct Settings<'a> {
    pub network: &'a Word,
    pub stellar: &'a Word,
    pub gateway: &'a Word,
    pub minimum: u64,
    pub maximum: u64,
    pub burst: u64,
    pub per_day: u64,
    pub operators: Group<'a>,
    pub cosigners: Group<'a>,
}

impl<'a> Settings<'a> {
    /// `None` for settings that no vault may have.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let (network, bytes) = bytes.split_first_chunk::<32>()?;
        let (stellar, bytes) = bytes.split_first_chunk::<32>()?;
        let (gateway, mut bytes) = bytes.split_first_chunk::<32>()?;
        let mut number = || {
            let (number, rest) = bytes.split_first_chunk::<8>()?;
            bytes = rest;
            Some(u64::from_le_bytes(*number))
        };
        let (minimum, maximum) = (number()?, number()?);
        let (burst, per_day) = (number()?, number()?);
        let (&[operator_quorum, cosigner_quorum, operators, cosigners], bytes) =
            bytes.split_first_chunk::<4>()?;
        let (names, rest) = bytes.as_chunks::<20>();
        if !rest.is_empty() || names.len() != usize::from(operators) + usize::from(cosigners) {
            return None;
        }
        let (operators, cosigners) = names.split_at(usize::from(operators));
        let settings = Self {
            network,
            stellar,
            gateway,
            minimum,
            maximum,
            burst,
            per_day,
            operators: Group {
                names: operators,
                quorum: operator_quorum.into(),
            },
            cosigners: Group {
                names: cosigners,
                quorum: cosigner_quorum.into(),
            },
        };
        settings.hold().then_some(settings)
    }

    fn hold(&self) -> bool {
        let group = |group: &Group| {
            group.names.len() <= GROUPS_MAX
                && group.quorum * 2 > group.names.len()
                && group.quorum <= group.names.len()
                && group.names.is_sorted_by(|a, b| a < b)
        };
        group(&self.operators)
            && group(&self.cosigners)
            && self.operators.quorum + self.cosigners.quorum <= SIGNATURES_MAX
            && !self
                .operators
                .names
                .iter()
                .any(|name| self.cosigners.names.contains(name))
            && self.minimum > 0
            && self.maximum / 2 >= self.minimum
            && self.burst >= self.maximum
            && self.burst <= u64::MAX / LAMPORTS_PER_UNIT
            && self.per_day > 0
    }
}
