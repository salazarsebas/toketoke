//! What a transaction signs, as a legacy message, and the addresses that a program derives.

use curve25519_dalek::edwards::CompressedEdwardsY;
use sha2::{Digest, Sha256};

use super::Key;
use crate::vault::{Error, Result};

#[derive(Clone, Copy)]
pub struct Account {
    key: Key,
    signer: bool,
    writable: bool,
}

impl Account {
    pub fn signer(key: Key) -> Self {
        Self {
            key,
            signer: true,
            writable: true,
        }
    }

    pub fn writable(key: Key) -> Self {
        Self {
            key,
            signer: false,
            writable: true,
        }
    }

    pub fn readonly(key: Key) -> Self {
        Self {
            key,
            signer: false,
            writable: false,
        }
    }
}

pub struct Instruction {
    pub program: Key,
    pub accounts: Vec<Account>,
    pub data: Vec<u8>,
}

/// The first address off the curve, counting the last seed down from 255. Nobody has a key for it.
pub fn derive(seeds: &[&[u8]], program: &Key) -> Key {
    let mut key = [0; 32];
    for bump in (0..=u8::MAX).rev() {
        let mut hash = Sha256::new();
        for seed in seeds {
            hash.update(seed);
        }
        hash.update([bump]);
        hash.update(program);
        hash.update(b"ProgramDerivedAddress");
        key = hash.finalize().into();
        if CompressedEdwardsY(key).decompress().is_none() {
            break;
        }
    }
    // All 256 on the curve has a chance of one in 2^256.
    key
}

/// The message of a transaction that only `payer` signs.
pub fn compile(payer: &Key, instructions: &[Instruction], blockhash: &Key) -> Result<Vec<u8>> {
    // Each account once, with all that any instruction needs of it.
    let mut accounts = vec![Account::signer(*payer)];
    for instruction in instructions {
        let program = Account::readonly(instruction.program);
        for account in instruction.accounts.iter().chain([&program]) {
            match accounts.iter_mut().find(|a| a.key == account.key) {
                Some(known) => known.writable |= account.writable,
                None => accounts.push(*account),
            }
        }
    }
    // The payer first, then the accounts that may change, then the others. The order among equals stays.
    accounts.sort_by_key(|a| (!a.signer, !a.writable));
    let readonly = accounts.iter().filter(|a| !a.writable).count();

    let mut message = vec![1, 0];
    length(&mut message, readonly)?;
    length(&mut message, accounts.len())?;
    for account in &accounts {
        message.extend(account.key);
    }
    message.extend(blockhash);
    length(&mut message, instructions.len())?;
    let place = |key: &Key| -> Result<u8> {
        let place = accounts.iter().position(|a| a.key == *key);
        place
            .and_then(|place| u8::try_from(place).ok())
            .ok_or_else(too_long)
    };
    for instruction in instructions {
        message.push(place(&instruction.program)?);
        length(&mut message, instruction.accounts.len())?;
        for account in &instruction.accounts {
            message.push(place(&account.key)?);
        }
        length(&mut message, instruction.data.len())?;
        message.extend(&instruction.data);
    }
    Ok(message)
}

/// A length as Solana writes it: seven bits in each byte, the lowest first.
fn length(out: &mut Vec<u8>, n: usize) -> Result<()> {
    let mut n = u16::try_from(n).map_err(|_| too_long())?;
    loop {
        let [low, _] = (n & 0x7f).to_le_bytes();
        n >>= 7;
        if n == 0 {
            out.push(low);
            return Ok(());
        }
        out.push(low | 0x80);
    }
}

fn too_long() -> Error {
    Error::Refused("too much for one transaction".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lengths() {
        let written = |n| {
            let mut out = Vec::new();
            length(&mut out, n).unwrap();
            out
        };
        assert_eq!(written(0x7f), [0x7f]);
        assert_eq!(written(0x80), [0x80, 0x01]);
        assert_eq!(written(0x3fff), [0xff, 0x7f]);
        assert_eq!(written(0x4000), [0x80, 0x80, 0x01]);
    }

    #[test]
    fn writes_a_message() {
        let (payer, to, program) = ([1; 32], [2; 32], [3; 32]);
        let instruction = Instruction {
            program,
            accounts: vec![
                Account::readonly([4; 32]),
                Account::writable(to),
                // Twice the payer: it is listed once.
                Account::readonly(payer),
            ],
            data: vec![9, 8],
        };
        let message = compile(&payer, &[instruction], &[5; 32]).unwrap();
        let expected = [
            &[1, 0, 2, 4][..],
            &payer,
            &to,
            &[4; 32],
            &program,
            &[5; 32],
            &[1, 3, 3, 2, 1, 0, 2, 9, 8],
        ];
        assert_eq!(message, expected.concat());
    }
}
