//! The few formats of Ethereum that the client needs: addresses, ABI words, RLP and a signed transaction.

use bitcoin::secp256k1::SecretKey;
use sha3::{Digest, Keccak256};
use toketoke_attestation::Word;

use crate::vault::{Guardians, Signature, sign, word};

pub fn keccak(bytes: &[u8]) -> Word {
    Keccak256::digest(bytes).into()
}

/// The first four bytes of a call name the function.
pub fn call(function: &str, args: &[u8]) -> Vec<u8> {
    [&keccak(function.as_bytes())[..4], args].concat()
}

/// An address as a word, from 20 bytes.
pub fn widen(address: &[u8; 20]) -> Word {
    let mut word = [0; 32];
    word[12..].copy_from_slice(address);
    word
}

fn narrow(address: &Word) -> [u8; 20] {
    let mut short = [0; 20];
    short.copy_from_slice(&address[12..]);
    short
}

/// Mixed case is a checksum (EIP-55), which has to be right then.
pub fn parse_address(text: &str) -> Option<Word> {
    let digits = text.strip_prefix("0x")?;
    let mut bytes = [0; 20];
    hex::decode_to_slice(digits, &mut bytes).ok()?;
    let address = widen(&bytes);
    let mixed = digits.bytes().any(|c| c.is_ascii_lowercase())
        && digits.bytes().any(|c| c.is_ascii_uppercase());
    (!mixed || show_address(&address) == text).then_some(address)
}

pub fn show_address(address: &Word) -> String {
    let digits = hex::encode(narrow(address));
    let hash = hex::encode(keccak(digits.as_bytes()));
    let checked = digits
        .chars()
        .zip(hash.chars())
        .map(|(c, h)| if h >= '8' { c.to_ascii_uppercase() } else { c });
    format!("0x{}", checked.collect::<String>())
}

/// Where the vault's CREATE2 puts the contract that hands the coins over: it pushes the vault and destroys itself.
pub fn deposit_address(vault: &Word, commit: &Word) -> Word {
    let vault = narrow(vault);
    let code = [&[0x73][..], &vault, &[0xff]].concat();
    let hash = keccak(&[&[0xff][..], &vault, commit, &keccak(&code)].concat());
    widen(&narrow(&hash))
}

/// The arguments of `release`, with the signatures that the vault wants out of `signatures`. `None` if a group has
/// too few.
pub fn release_args(
    guardians: &Guardians,
    id: &Word,
    recipient: &Word,
    units: u64,
    digest: &Word,
    signatures: &[Signature],
) -> Option<Vec<u8>> {
    let group = |keys: &[[u8; 20]], quorum: usize| {
        let mut found = std::collections::BTreeMap::new();
        for signature in signatures {
            let signer = crate::vault::signer(digest, signature);
            if let Some(i) = signer.and_then(|s| keys.iter().position(|k| *k == s)) {
                found.insert(i, signature);
            }
        }
        if found.len() < quorum {
            return None;
        }
        let mut bitmap = [0; 32];
        let mut list = Vec::new();
        for (i, signature) in found.into_iter().take(quorum) {
            // The vault allows 256 guardians, so the byte exists.
            bitmap[31 - i / 8] |= 1 << (i % 8);
            list.extend_from_slice(signature);
        }
        Some(encode_group(keys, quorum, &bitmap, &list))
    };
    let operators = group(&guardians.operators, guardians.operator_quorum)?;
    let cosigners = group(&guardians.cosigners, guardians.cosigner_quorum)?;
    let first = 5 * 32;
    let second = first + operators.len();
    let head = [*id, *recipient, word(units), length(first), length(second)];
    Some([head.concat(), operators, cosigners].concat())
}

pub fn length(n: usize) -> Word {
    // A length in memory always fits.
    word(u64::try_from(n).unwrap_or(u64::MAX))
}

fn encode_group(keys: &[[u8; 20]], quorum: usize, bitmap: &Word, signatures: &[u8]) -> Vec<u8> {
    let head = 4 * 32;
    let mut out = [
        length(head),
        length(quorum),
        *bitmap,
        length(head + 32 * (1 + keys.len())),
    ]
    .concat();
    out.extend(length(keys.len()));
    out.extend(keys.iter().flat_map(widen));
    out.extend(length(signatures.len()));
    out.extend(signatures);
    out.resize(out.len().next_multiple_of(32), 0);
    out
}

/// The word at `at`, as a number that can index.
fn number(data: &[u8], at: usize) -> Option<usize> {
    let word = data.get(at..at.checked_add(32)?)?;
    let (zeros, low) = word.split_at(24);
    let low = u64::from_be_bytes(low.try_into().ok()?);
    zeros
        .iter()
        .all(|b| *b == 0)
        .then(|| usize::try_from(low).ok())?
}

/// The data of the event that the vault emits when it is made.
pub fn decode_guardians(data: &[u8]) -> Option<Guardians> {
    let list = |at: usize| {
        let start = number(data, at)?;
        let count = number(data, start)?;
        let items = data.get(start.checked_add(32)?..)?;
        let items = items.get(..count.checked_mul(32)?)?;
        let item = |w: &Word| w[12..].try_into().ok();
        items
            .as_chunks()
            .0
            .iter()
            .map(item)
            .collect::<Option<Vec<_>>>()
    };
    Some(Guardians {
        operators: list(0)?,
        operator_quorum: number(data, 32)?,
        cosigners: list(64)?,
        cosigner_quorum: number(data, 96)?,
    })
}

pub enum Rlp {
    Bytes(Vec<u8>),
    List(Vec<Rlp>),
}

impl Rlp {
    /// Numbers are bytes without zeros in front.
    pub fn number(n: u128) -> Rlp {
        Rlp::trimmed(&n.to_be_bytes())
    }

    fn trimmed(bytes: &[u8]) -> Rlp {
        let zeros = bytes.iter().take_while(|b| **b == 0).count();
        Rlp::Bytes(bytes[zeros..].to_vec())
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Rlp::Bytes(b) if b.len() == 1 && b[0] < 0x80 => b.clone(),
            Rlp::Bytes(b) => prefixed(0x80, b),
            Rlp::List(items) => {
                let inside: Vec<u8> = items.iter().flat_map(Rlp::encode).collect();
                prefixed(0xc0, &inside)
            }
        }
    }
}

fn prefixed(offset: u8, payload: &[u8]) -> Vec<u8> {
    let length = payload.len();
    let mut out = Vec::with_capacity(length + 9);
    match u8::try_from(length) {
        Ok(short @ 0..56) => out.push(offset + short),
        _ => {
            let bytes = length.to_be_bytes();
            let zeros = bytes.iter().take_while(|b| **b == 0).count();
            // At most the eight bytes of a usize.
            out.push(offset + 55 + u8::try_from(bytes.len() - zeros).unwrap_or(8));
            out.extend(&bytes[zeros..]);
        }
    }
    out.extend(payload);
    out
}

/// Takes the first item off `data` and returns what is inside it.
fn take<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (&first, rest) = data.split_first()?;
    let (skip, length) = match first {
        0..0x80 => (0, 1),
        0x80..0xb8 => (1, usize::from(first - 0x80)),
        0xc0..0xf8 => (1, usize::from(first - 0xc0)),
        _ => {
            let size = usize::from(if first < 0xc0 {
                first - 0xb7
            } else {
                first - 0xf7
            });
            let length = rest.get(..size)?.iter().try_fold(0usize, |n, b| {
                n.checked_mul(256)?.checked_add(usize::from(*b))
            })?;
            (1 + size, length)
        }
    };
    let end = skip.checked_add(length)?;
    let inside = data.get(skip..end)?;
    *data = &data[end..];
    Some(inside)
}

/// A transaction of type 2 (EIP-1559).
pub struct Transaction {
    pub chain: u64,
    pub nonce: u64,
    pub tip: u128,
    pub max_fee: u128,
    pub gas: u64,
    pub to: Word,
    pub data: Vec<u8>,
}

impl Transaction {
    pub fn sign(&self, key: &SecretKey) -> Vec<u8> {
        let mut fields = vec![
            Rlp::number(self.chain.into()),
            Rlp::number(self.nonce.into()),
            Rlp::number(self.tip),
            Rlp::number(self.max_fee),
            Rlp::number(self.gas.into()),
            Rlp::Bytes(narrow(&self.to).to_vec()),
            // No value and an empty access list.
            Rlp::number(0),
            Rlp::Bytes(self.data.clone()),
            Rlp::List(Vec::new()),
        ];
        let typed = |fields| [vec![2], Rlp::List(fields).encode()].concat();
        let unsigned = [vec![2], prefixed(0xc0, &encode_all(&fields))].concat();
        let signature = sign(key, &keccak(&unsigned));
        fields.push(Rlp::number(u128::from(signature[64] - 27)));
        fields.push(Rlp::trimmed(&signature[..32]));
        fields.push(Rlp::trimmed(&signature[32..64]));
        typed(fields)
    }

    /// The nonce, tip and fee limit of a signed transaction.
    pub fn terms(envelope: &[u8]) -> Option<(u64, u128, u128)> {
        let mut data = envelope.strip_prefix(&[2])?;
        let mut fields = take(&mut data)?;
        let mut number = || {
            take(&mut fields)?.iter().try_fold(0u128, |n, b| {
                n.checked_mul(256)?.checked_add(u128::from(*b))
            })
        };
        let _chain = number()?;
        let nonce = u64::try_from(number()?).ok()?;
        Some((nonce, number()?, number()?))
    }
}

fn encode_all(items: &[Rlp]) -> Vec<u8> {
    items.iter().flat_map(Rlp::encode).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test {
    use super::*;

    #[test]
    fn addresses_are_checked_and_written_as_eip_55_says() {
        for good in [
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359",
        ] {
            let address = parse_address(good).unwrap();
            assert_eq!(show_address(&address), good);
            assert_eq!(parse_address(&good.to_lowercase()), Some(address));
        }
        let typo = "0x5AAeb6053F3E94C9b9A09f33669435E7Ef1BeAed";
        assert_eq!(parse_address(typo), None);
        assert_eq!(
            parse_address("5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"),
            None
        );
        assert_eq!(parse_address("0x5aaeb605"), None);
    }

    #[test]
    fn rlp() {
        let bytes = |b: &[u8]| Rlp::Bytes(b.to_vec());
        assert_eq!(bytes(b"dog").encode(), b"\x83dog");
        assert_eq!(Rlp::number(0).encode(), [0x80]);
        assert_eq!(Rlp::number(15).encode(), [15]);
        assert_eq!(Rlp::number(1024).encode(), [0x82, 4, 0]);
        let list = Rlp::List(vec![bytes(b"cat"), bytes(b"dog")]);
        assert_eq!(list.encode(), b"\xc8\x83cat\x83dog");
        let long = bytes(&[b'a'; 56]).encode();
        assert_eq!(long[..2], [0xb8, 56]);
        assert_eq!(take(&mut &long[..]), Some(&[b'a'; 56][..]));
    }

    #[test]
    fn the_terms_of_a_transaction_can_be_read_back() {
        let key = SecretKey::from_slice(&[1; 32]).unwrap();
        let transaction = Transaction {
            chain: 11_155_111,
            nonce: 7,
            tip: 1_500_000_000,
            max_fee: 3_000_000_000,
            gas: 100_000,
            to: widen(&[5; 20]),
            data: vec![9; 100],
        };
        let envelope = transaction.sign(&key);
        let terms = Some((7, 1_500_000_000, 3_000_000_000));
        assert_eq!(Transaction::terms(&envelope), terms);
    }
}
