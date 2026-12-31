//! The Bitcoin transaction behind a record.
//!
//! Nobody hands the bridge a finished transaction. It is given coins and
//! withdrawals and writes the transaction itself, so an output that nobody
//! asked for cannot be overlooked: there is no place to put one.
//!
//! Only outpoints of native segwit coins ever get in, so the id does not depend
//! on signatures and is known before anybody signs.

use crate::buf::Buf;

/// Coins and payees of one record. A Stellar transaction may write 200 ledger
/// entries. The record, the books, the escrow, the issuer and the relayer's nonce
/// take one each.
pub const MAX_PARTS: usize = 195;
pub const OUTPOINT: usize = 36;
/// Value (8), length of the script (1), and the longest script a payout may use.
const OUTPUT: usize = 43;

/// Version 3 (BIP 431): an unconfirmed child has at most 1,000 virtual bytes, so
/// nobody can pin the transaction with a large cheap one.
const VERSION: u32 = 3;
/// Limit of the relay policy for that version.
pub const MAX_VSIZE: u32 = 10_000;
/// Opens neither second branch and allows replacement.
const SEQUENCE: [u8; 4] = 0xffff_fffdu32.to_le_bytes();
/// An output of nothing that anybody can spend (BIP 433). The transaction pays
/// no fee. Whoever wants it mined pays with a child.
const ANCHOR: [u8; 13] = [0, 0, 0, 0, 0, 0, 0, 0, 4, 0x51, 0x02, 0x4e, 0x73];

/// Every part, one output to the vault, the anchor and the fixed fields.
pub type Raw = Buf<{ (MAX_PARTS + 1) * OUTPUT + 27 }>;
pub type Outputs = Buf<{ MAX_PARTS * OUTPUT }>;

/// Appends an output the way Bitcoin writes it.
pub fn put_output<const N: usize>(to: &mut Buf<N>, sats: i64, script: &[u8]) {
    to.put(&sats.to_le_bytes())
        .push(u8::try_from(script.len()).expect("a standard script"))
        .put(script);
}

/// Spends `inputs` (outpoints), pays `count` payees with the outputs in
/// `payees`, and sends `back` to the vault in `parts` outputs.
pub fn write(
    inputs: &[u8],
    payees: &[u8],
    count: u32,
    vault: &[u8; 34],
    back: i64,
    parts: u32,
) -> Raw {
    let mut b = Raw::new();
    b.put(&VERSION.to_le_bytes())
        .compact_size(inputs.len() / OUTPOINT);
    for o in inputs.as_chunks::<OUTPOINT>().0 {
        b.put(o).push(0).put(&SEQUENCE);
    }
    b.compact_size((count + parts + 1) as usize).put(payees);
    for i in 0..parts {
        put_output(&mut b, part(back, parts, i), vault);
    }
    b.put(&ANCHOR).put(&[0; 4]);
    b
}

/// Value of part `i` when `total` is split evenly. The last one takes the rest.
pub fn part(total: i64, parts: u32, i: u32) -> i64 {
    let each = total / parts as i64;
    if i + 1 == parts {
        total - each * i as i64
    } else {
        each
    }
}

/// Virtual size of the signed transaction, rounded up.
pub fn vsize(raw: &Raw, witness: u32) -> u32 {
    // Two bytes of marker and flag count like witness data.
    (length(raw.as_slice()) * 4 + 2 + witness).div_ceil(4)
}

/// Most bytes of witness that an input held by both locks can need: the number
/// of items, the empty item each `CHECKMULTISIG` wants, signatures of 72 bytes
/// with their length, the item that picks the first branch, and the script. A
/// transaction larger than nodes relay would lock its coins, so this is the
/// upper bound and not the average.
pub fn witness(signatures: u32, script: &[u8]) -> u32 {
    let prefix = if script.len() < 0xfd { 1 } else { 3 };
    5 + 73 * signatures + prefix + length(script)
}

fn length(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).expect("no buffer here is that long")
}
