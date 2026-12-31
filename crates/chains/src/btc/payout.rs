//! From signatures to a transaction Bitcoin accepts, and the child that pays the miner for it.

use std::collections::BTreeMap;

use bitcoin::{
    Address, Amount, CompressedPublicKey, KnownHrp, OutPoint, ScriptBuf, Sequence, Transaction,
    TxIn, TxOut, Witness,
    absolute::LockTime,
    hashes::Hash,
    opcodes::all::{OP_CHECKMULTISIG, OP_CHECKMULTISIGVERIFY, OP_ELSE, OP_IF},
    script::{Instruction, Script},
    secp256k1::{All, Message, Secp256k1, SecretKey, ecdsa::Signature},
    sighash::{EcdsaSighashType, SighashCache},
    transaction::Version,
};

use super::proof::stripped;

/// A compressed public key.
pub type Key = [u8; 33];

/// An output of nothing that anybody can spend (BIP 433).
pub const ANCHOR: [u8; 4] = [0x51, 0x02, 0x4e, 0x73];
/// Version 3 (BIP 431): the child of such a transaction has at most 1,000 virtual bytes.
const VERSION: Version = Version(3);
/// Smallest change of the child worth an output.
const DUST: u64 = 546;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not the witness script of a vault or a deposit")]
    Script,
    #[error("one witness script and value per input")]
    Inputs,
    #[error("the {group} have {have} of {need} signatures")]
    Missing {
        group: &'static str,
        have: usize,
        need: usize,
    },
    #[error("the fee wallet cannot pay {0} satoshis")]
    FeeWallet(u64),
}

/// What an input spends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spend {
    pub witness_script: ScriptBuf,
    pub sats: u64,
}

/// Any `need` of `keys`, in the order of the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub need: usize,
    pub keys: Vec<Key>,
}

/// The two groups that have to sign, read from the first branch of a vault or deposit script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locks {
    pub operators: Group,
    pub cosigners: Group,
}

pub fn locks(script: &Script) -> Result<Locks, Error> {
    let mut code = script.instructions();
    let mut next = || code.next().and_then(Result::ok).ok_or(Error::Script);
    let number = |i: Instruction| match i {
        Instruction::Op(op) => usize::from(op.to_u8())
            .checked_sub(0x50)
            .filter(|n| (1..=16).contains(n)),
        Instruction::PushBytes(_) => None,
    };
    if next()? != Instruction::Op(OP_IF) {
        return Err(Error::Script);
    }
    let mut group = |end| {
        let need = number(next()?).ok_or(Error::Script)?;
        let mut keys = Vec::new();
        loop {
            match next()? {
                Instruction::PushBytes(b) => {
                    keys.push(Key::try_from(b.as_bytes()).map_err(|_| Error::Script)?)
                }
                count => {
                    let ok = number(count) == Some(keys.len()) && need <= keys.len();
                    return match ok && next()? == Instruction::Op(end) {
                        true => Ok(Group { need, keys }),
                        false => Err(Error::Script),
                    };
                }
            }
        }
    };
    let found = Locks {
        operators: group(OP_CHECKMULTISIGVERIFY)?,
        cosigners: group(OP_CHECKMULTISIG)?,
    };
    match next()? == Instruction::Op(OP_ELSE) {
        true => Ok(found),
        false => Err(Error::Script),
    }
}

pub fn public_key(secret: &SecretKey) -> Key {
    secret.public_key(&Secp256k1::signing_only()).serialize()
}

/// The BIP 143 digest of input `i` with SIGHASH_ALL.
fn digest(
    cache: &mut SighashCache<&Transaction>,
    i: usize,
    spend: &Spend,
) -> Result<Message, Error> {
    let value = Amount::from_sat(spend.sats);
    let hash = cache.p2wsh_signature_hash(i, &spend.witness_script, value, EcdsaSighashType::All);
    Ok(Message::from_digest(
        hash.map_err(|_| Error::Inputs)?.to_byte_array(),
    ))
}

/// One signature per input, DER with the sighash byte.
pub fn sign(tx: &Transaction, spends: &[Spend], secret: &SecretKey) -> Result<Vec<Vec<u8>>, Error> {
    if spends.len() != tx.input.len() {
        return Err(Error::Inputs);
    }
    let secp = Secp256k1::signing_only();
    let mut cache = SighashCache::new(tx);
    spends
        .iter()
        .enumerate()
        .map(|(i, spend)| {
            let signature = secp.sign_ecdsa(&digest(&mut cache, i, spend)?, secret);
            let mut bytes = signature.serialize_der().to_vec();
            bytes.push(1);
            Ok(bytes)
        })
        .collect()
}

fn valid(secp: &Secp256k1<All>, message: &Message, key: &Key, signature: &[u8]) -> bool {
    let Some((1, der)) = signature.split_last().map(|(t, d)| (*t, d)) else {
        return false;
    };
    let Ok(key) = bitcoin::secp256k1::PublicKey::from_slice(key) else {
        return false;
    };
    Signature::from_der(der).is_ok_and(|s| secp.verify_ecdsa(message, &s, &key).is_ok())
}

/// Whether `signatures` are those of `key` for every input, with a low S as Bitcoin relays them.
pub fn verify(tx: &Transaction, spends: &[Spend], key: &Key, signatures: &[Vec<u8>]) -> bool {
    let secp = Secp256k1::new();
    let mut cache = SighashCache::new(tx);
    spends.len() == tx.input.len()
        && signatures.len() == tx.input.len()
        && spends
            .iter()
            .zip(signatures)
            .enumerate()
            .all(|(i, (spend, s))| {
                digest(&mut cache, i, spend).is_ok_and(|m| valid(&secp, &m, key, s))
            })
}

/// The transaction with its witnesses, built from the signatures collected per key. Signatures that do not verify are
/// ignored.
pub fn finish(
    tx: &Transaction,
    spends: &[Spend],
    signatures: &BTreeMap<Key, Vec<Vec<u8>>>,
) -> Result<Transaction, Error> {
    if spends.len() != tx.input.len() {
        return Err(Error::Inputs);
    }
    let secp = Secp256k1::new();
    let mut cache = SighashCache::new(tx);
    let mut witnesses = Vec::with_capacity(spends.len());
    for (i, spend) in spends.iter().enumerate() {
        let locks = locks(&spend.witness_script)?;
        let message = digest(&mut cache, i, spend)?;
        let pick = |group: &Group, name| {
            let found: Vec<Vec<u8>> = group
                .keys
                .iter()
                .filter_map(|key| {
                    let signature = signatures.get(key)?.get(i)?;
                    valid(&secp, &message, key, signature).then(|| signature.clone())
                })
                .take(group.need)
                .collect();
            match found.len() == group.need {
                true => Ok(found),
                false => Err(Error::Missing {
                    group: name,
                    have: found.len(),
                    need: group.need,
                }),
            }
        };
        // Bottom of the stack first. CHECKMULTISIG takes one item more than it uses, and OP_IF takes the last.
        let mut witness = Witness::new();
        witness.push([]);
        pick(&locks.cosigners, "co-signers")?
            .iter()
            .for_each(|s| witness.push(s));
        witness.push([]);
        pick(&locks.operators, "operators")?
            .iter()
            .for_each(|s| witness.push(s));
        witness.push([1]);
        witness.push(spend.witness_script.as_bytes());
        witnesses.push(witness);
    }
    let mut signed = tx.clone();
    for (input, witness) in signed.input.iter_mut().zip(witnesses) {
        input.witness = witness;
    }
    Ok(signed)
}

/// A coin of the fee wallet, which is a plain P2WPKH key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeCoin {
    pub outpoint: OutPoint,
    pub sats: u64,
}

pub fn fee_wallet_script(secret: &SecretKey) -> ScriptBuf {
    let key = CompressedPublicKey(secret.public_key(&Secp256k1::signing_only()));
    ScriptBuf::new_p2wpkh(&key.wpubkey_hash())
}

pub fn fee_wallet_address(secret: &SecretKey, hrp: KnownHrp) -> Address {
    let key = CompressedPublicKey(secret.public_key(&Secp256k1::signing_only()));
    Address::p2wpkh(&key, hrp)
}

/// The child of `parent`, which pays no fee of its own: spends its anchor and coins of the fee wallet and pays for
/// both at `sats_per_vbyte`. Signed.
pub fn pay_for_parent(
    parent: &Transaction,
    coins: &[FeeCoin],
    secret: &SecretKey,
    sats_per_vbyte: u64,
) -> Result<Transaction, Error> {
    let anchor = (0u32..)
        .zip(&parent.output)
        .find(|(_, o)| o.script_pubkey.as_bytes() == ANCHOR)
        .ok_or(Error::Script)?;
    let script = fee_wallet_script(secret);
    let parent_size = u64::try_from(parent.vsize()).unwrap_or(u64::MAX);
    let mut coins = coins.to_vec();
    coins.sort_by_key(|c| std::cmp::Reverse(c.sats));

    let input = |previous_output| TxIn {
        previous_output,
        script_sig: ScriptBuf::new(),
        sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
        witness: Witness::new(),
    };
    let anchor_point = OutPoint {
        txid: parent.compute_txid(),
        vout: anchor.0,
    };
    let (mut inputs, mut total, mut fee) = (vec![input(anchor_point)], anchor.1.value.to_sat(), 0);
    for (count, coin) in (1u64..).zip(&coins) {
        inputs.push(input(coin.outpoint));
        total += coin.sats;
        // Overhead, anchor input and one output, then 68 virtual bytes per coin.
        fee = sats_per_vbyte.saturating_mul(parent_size.saturating_add(95 + 68 * count));
        if total >= fee.saturating_add(DUST) {
            break;
        }
    }
    let change = total
        .checked_sub(fee)
        .filter(|c| *c >= DUST && inputs.len() > 1)
        .ok_or(Error::FeeWallet(fee))?;
    let output = vec![TxOut {
        value: Amount::from_sat(change),
        script_pubkey: script,
    }];
    let mut child = Transaction {
        version: VERSION,
        lock_time: LockTime::ZERO,
        input: inputs,
        output,
    };

    let secp = Secp256k1::signing_only();
    let public = secret.public_key(&secp);
    let spent = fee_wallet_script(secret);
    let unsigned = child.clone();
    let mut cache = SighashCache::new(&unsigned);
    for (i, outpoint) in unsigned
        .input
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, x)| (i, x.previous_output))
    {
        let coin = coins
            .iter()
            .find(|c| c.outpoint == outpoint)
            .ok_or(Error::Inputs)?;
        let value = Amount::from_sat(coin.sats);
        let hash = cache
            .p2wpkh_signature_hash(i, &spent, value, EcdsaSighashType::All)
            .map_err(|_| Error::Inputs)?;
        let signature = secp.sign_ecdsa(&Message::from_digest(hash.to_byte_array()), secret);
        let signature = bitcoin::ecdsa::Signature {
            signature,
            sighash_type: EcdsaSighashType::All,
        };
        child.input[i].witness = Witness::p2wpkh(&signature, &public);
    }
    Ok(child)
}

/// The id of a transaction from its bytes without witnesses.
pub fn txid(tx: &Transaction) -> bitcoin::Txid {
    bitcoin::Txid::from_byte_array(toketoke_bitcoin::hash::sha256d(
        &toketoke_bitcoin::hash::Native,
        &stripped(tx),
    ))
}
