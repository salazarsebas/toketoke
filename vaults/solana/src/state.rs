//! The account of a vault: what changes with a call, the settings that stay, the groups and the ones that are pending.

use pinocchio::error::ProgramError;

use crate::settings::{FIXED, GROUPS_MAX};

/// First byte of the account.
pub const VAULT: u8 = 1;

const HEADER: usize = 38;
pub const SETTINGS: usize = HEADER;
pub const GROUPS: usize = SETTINGS + FIXED;
pub const PENDING: usize = GROUPS + GROUPS_MAX;
/// Always the same, with room for the largest groups twice, so that a change of keys needs no rent.
pub const SIZE: usize = PENDING + GROUPS_MAX;

/// Who asked for the pending groups.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Pending {
    None = 0,
    Guardians = 1,
    Recovery = 2,
}

/// The header, little-endian: tag, bucket, its time, active, set, kind of the pending groups, time they were named.
pub struct State {
    pub available: u64,
    pub refilled: i64,
    /// Time of the last call that both groups signed, apart from releases.
    pub active: i64,
    /// Grows with every change of the groups. It is in all that guardians sign.
    pub set: u32,
    pub pending: Pending,
    pub since: i64,
}

impl State {
    pub fn read(bytes: &[u8]) -> Result<Self, ProgramError> {
        let (header, _) = bytes
            .split_first_chunk::<HEADER>()
            .ok_or(ProgramError::InvalidAccountData)?;
        let word = |at: usize| -> [u8; 8] { core::array::from_fn(|i| header[at + i]) };
        Ok(Self {
            available: u64::from_le_bytes(word(1)),
            refilled: i64::from_le_bytes(word(9)),
            active: i64::from_le_bytes(word(17)),
            set: u32::from_le_bytes(core::array::from_fn(|i| header[25 + i])),
            pending: match header[29] {
                0 => Pending::None,
                1 => Pending::Guardians,
                2 => Pending::Recovery,
                _ => return Err(ProgramError::InvalidAccountData),
            },
            since: i64::from_le_bytes(word(30)),
        })
    }

    pub fn write(&self, bytes: &mut [u8]) {
        bytes[0] = VAULT;
        bytes[1..9].copy_from_slice(&self.available.to_le_bytes());
        bytes[9..17].copy_from_slice(&self.refilled.to_le_bytes());
        bytes[17..25].copy_from_slice(&self.active.to_le_bytes());
        bytes[25..29].copy_from_slice(&self.set.to_le_bytes());
        bytes[29] = self.pending as u8;
        bytes[30..38].copy_from_slice(&self.since.to_le_bytes());
    }

    /// Both groups signed within the last days. That ends a recovery, which is for guardians who are gone, and leaves a change of
    /// their own as it is. The clock of the cluster is an estimate and may step back; this time does not.
    pub fn alive(&mut self, now: i64) {
        self.active = self.active.max(now);
        if self.pending == Pending::Recovery {
            self.pending = Pending::None;
            self.since = 0;
        }
    }
}

/// Writes groups to their place, `GROUPS` or `PENDING`, and zeros after them.
pub fn put(bytes: &mut [u8], at: usize, groups: &[u8]) {
    let (place, rest) = bytes[at..at + GROUPS_MAX].split_at_mut(groups.len());
    place.copy_from_slice(groups);
    rest.fill(0);
}
