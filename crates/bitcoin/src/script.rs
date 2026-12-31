//! Scripts that hold the bitcoin. The contract and every client build them from
//! the same public inputs, so an address can be recomputed instead of trusted.
//!
//! Both start with the vault's two locks. Their second branch opens by age
//! alone, counted from the coin's own confirmation (BIP 68):
//!
//! ```text
//! vault    IF locks ELSE <age> CSV VERIFY <2> R1 R2 R3 <3> CHECKMULTISIG ENDIF
//! deposit  IF locks ELSE <commit> DROP <age> CSV DROP
//!             DUP HASH160 <key hash> EQUALVERIFY CHECKSIG ENDIF
//! locks    <5> O1..O7 <7> CHECKMULTISIGVERIFY <2> C1 C2 C3 <3> CHECKMULTISIG
//! ```
//!
//! The vault's script is what this descriptor stands for, so any signer that
//! reads descriptors can spend it:
//! `wsh(or_i(and_v(v:multi(5,O),multi(2,C)),and_v(v:older(age),multi(2,R))))`

use crate::buf::Buf;
use crate::hash::{H256, Sha256};

const OP_PUSH20: u8 = 0x14;
const OP_PUSH32: u8 = 0x20;
const OP_PUSH33: u8 = 0x21;
const OP_IF: u8 = 0x63;
const OP_ELSE: u8 = 0x67;
const OP_ENDIF: u8 = 0x68;
const OP_VERIFY: u8 = 0x69;
const OP_DROP: u8 = 0x75;
const OP_DUP: u8 = 0x76;
const OP_EQUALVERIFY: u8 = 0x88;
const OP_HASH160: u8 = 0xa9;
const OP_CHECKSIG: u8 = 0xac;
const OP_CHECKMULTISIG: u8 = 0xae;
const OP_CHECKMULTISIGVERIFY: u8 = 0xaf;
const OP_CSV: u8 = 0xb2;

pub const KEY: usize = 33;
/// Fits 22 keys next to everything else.
pub const SCRIPT_CAP: usize = 832;
pub type Script = Buf<SCRIPT_CAP>;

/// Any `need` of these compressed keys, 33 bytes each.
#[derive(Clone, Copy)]
pub struct Group<'a> {
    pub need: u32,
    pub keys: &'a [u8],
}

/// Both groups have to sign.
#[derive(Clone, Copy)]
pub struct Locks<'a> {
    pub operators: Group<'a>,
    pub cosigners: Group<'a>,
}

/// Pushes a script number with minimal encoding.
#[expect(clippy::cast_possible_truncation, reason = "at most 16, and at most 5")]
fn push_num(s: &mut Script, n: u32) {
    match n {
        0 => {
            s.push(0);
        }
        1..=16 => {
            s.push(0x50 + n as u8);
        }
        _ => {
            let le = n.to_le_bytes();
            let len = 4 - n.leading_zeros() as usize / 8;
            let pad = le[len - 1] & 0x80 != 0;
            s.push((len + pad as usize) as u8).put(&le[..len]);
            if pad {
                s.push(0);
            }
        }
    }
}

fn multisig(s: &mut Script, g: &Group, check: u8) {
    push_num(s, g.need);
    for key in g.keys.as_chunks::<KEY>().0 {
        s.push(OP_PUSH33).put(key);
    }
    push_num(s, u32::try_from(g.keys.len() / KEY).expect("few keys"));
    s.push(check);
}

fn first_branch(locks: &Locks) -> Script {
    let mut s = Script::new();
    s.push(OP_IF);
    multisig(&mut s, &locks.operators, OP_CHECKMULTISIGVERIFY);
    multisig(&mut s, &locks.cosigners, OP_CHECKMULTISIG);
    s.push(OP_ELSE);
    s
}

/// Witness script of the vault. `recovery` can spend a coin that is `age`
/// blocks old.
pub fn vault_script(locks: &Locks, recovery: &Group, age: u32) -> Script {
    let mut s = first_branch(locks);
    push_num(&mut s, age);
    s.push(OP_CSV).push(OP_VERIFY);
    multisig(&mut s, recovery, OP_CHECKMULTISIG);
    s.push(OP_ENDIF);
    s
}

/// Witness script of a deposit. `refund` is the hash of the depositor's key,
/// which can spend the deposit once it is `age` blocks old.
pub fn deposit_script(locks: &Locks, commit: &H256, refund: &[u8; 20], age: u32) -> Script {
    let mut s = first_branch(locks);
    s.push(OP_PUSH32).put(commit).push(OP_DROP);
    push_num(&mut s, age);
    s.push(OP_CSV).push(OP_DROP);
    s.push(OP_DUP).push(OP_HASH160).push(OP_PUSH20).put(refund);
    s.push(OP_EQUALVERIFY).push(OP_CHECKSIG).push(OP_ENDIF);
    s
}

/// An account or a contract on Stellar, as a deposit address commits to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Party {
    /// The ed25519 key of an account.
    Account([u8; 32]),
    /// The id of a contract.
    Contract([u8; 32]),
}

/// What a deposit script commits to: the bridge on its network, who gets the
/// tokens, and a number that makes several addresses for one recipient.
pub fn deposit_commit<S: Sha256>(
    s: &S,
    stellar_network: &H256,
    salt: u32,
    bridge: &Party,
    to: &Party,
) -> H256 {
    let mut b = Buf::<128>::new();
    b.put(b"toketoke deposit v1")
        .put(stellar_network)
        .put(&salt.to_be_bytes());
    for party in [bridge, to] {
        match party {
            Party::Account(id) => b.push(0).put(id),
            Party::Contract(id) => b.push(1).put(id),
        };
    }
    s.sha256(b.as_slice())
}

/// `OP_0 <SHA256(script)>`
pub fn p2wsh(script_hash: &H256) -> [u8; 34] {
    let mut spk = [0u8; 34];
    spk[1] = OP_PUSH32;
    spk[2..].copy_from_slice(script_hash);
    spk
}

/// `OP_0 <HASH160(key)>`
pub fn p2wpkh(key_hash: &[u8; 20]) -> [u8; 22] {
    let mut spk = [0u8; 22];
    spk[1] = OP_PUSH20;
    spk[2..].copy_from_slice(key_hash);
    spk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_numbers_are_minimal() {
        for (n, want) in [
            (1u32, "51"),
            (16, "60"),
            (17, "0111"),
            (127, "017f"),
            (128, "028000"),
            (144, "029000"),
            (4320, "02e010"),
            (26280, "02a866"),
            (32768, "03008000"),
            (65535, "03ffff00"),
        ] {
            let mut s = Script::new();
            push_num(&mut s, n);
            assert_eq!(hex::encode(s.as_slice()), want, "{n}");
        }
    }
}
