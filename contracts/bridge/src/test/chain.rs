//! A Bitcoin network small enough to search: blocks with real headers, unspent
//! outputs, and every transaction that was ever signed. Shares no code with the
//! contract except the header hash that the light client checks.

use sha2::{Digest, Sha256 as Sha2};
use std::collections::{BTreeMap, BTreeSet};
use std::vec;
use std::vec::Vec;
use toketoke_bitcoin::hash::Native;
use toketoke_bitcoin::header::{Header, target_from_bits};
use toketoke_bitcoin::u256::U256;

pub type Id = [u8; 32];
pub type Point = (Id, u32);

pub const BITS: u32 = 0x207f_ffff;
/// Outpoints that start like this are money from outside the simulation. Each
/// can be spent once and holds as much as the spender needs.
const OUTSIDE: [u8; 24] = [0xee; 24];

pub fn once(data: &[u8]) -> Id {
    Sha2::digest(data).into()
}

pub fn twice(data: &[u8]) -> Id {
    once(&once(data))
}

pub fn outside(n: u64) -> Point {
    let mut id = [0u8; 32];
    id[..24].copy_from_slice(&OUTSIDE);
    id[24..].copy_from_slice(&n.to_be_bytes());
    (id, 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tx {
    pub version: u32,
    pub inputs: Vec<Point>,
    pub outputs: Vec<(i64, Vec<u8>)>,
}

impl Tx {
    pub fn new(inputs: Vec<Point>, outputs: Vec<(i64, Vec<u8>)>) -> Self {
        Tx {
            version: 2,
            inputs,
            outputs,
        }
    }

    pub fn raw(&self) -> Vec<u8> {
        let mut t = self.version.to_le_bytes().to_vec();
        t.push(self.inputs.len() as u8);
        for (id, n) in &self.inputs {
            t.extend_from_slice(id);
            t.extend_from_slice(&n.to_le_bytes());
            t.push(0);
            t.extend_from_slice(&0xffff_fffdu32.to_le_bytes());
        }
        t.push(self.outputs.len() as u8);
        for (sats, script) in &self.outputs {
            t.extend_from_slice(&sats.to_le_bytes());
            // Short enough for one byte.
            t.push(u8::try_from(script.len()).unwrap());
            t.extend_from_slice(script);
        }
        t.extend_from_slice(&[0; 4]);
        t
    }

    pub fn id(&self) -> Id {
        twice(&self.raw())
    }

    /// Reads a transaction without witness data and with empty input scripts.
    pub fn read(raw: &[u8]) -> Self {
        let mut at = 0;
        let mut take = |n: usize| {
            at += n;
            &raw[at - n..at]
        };
        let version = u32::from_le_bytes(take(4).try_into().unwrap());
        let mut t = Tx {
            version,
            inputs: vec![],
            outputs: vec![],
        };
        for _ in 0..take(1)[0] {
            let id = take(32).try_into().unwrap();
            t.inputs
                .push((id, u32::from_le_bytes(take(4).try_into().unwrap())));
            assert_eq!(take(1), [0], "an input script");
            assert_eq!(take(4), 0xffff_fffdu32.to_le_bytes());
        }
        for _ in 0..take(1)[0] {
            let sats = i64::from_le_bytes(take(8).try_into().unwrap());
            let len = take(1)[0] as usize;
            t.outputs.push((sats, take(len).to_vec()));
        }
        assert_eq!(take(4), [0; 4], "lock time");
        assert_eq!(at, raw.len());
        t
    }
}

/// A signed transaction. Signatures do not expire, so it stays available.
#[derive(Clone)]
pub struct Signed {
    pub tx: Tx,
    /// Blocks its first input must have, for a depositor's refund.
    pub csv: u32,
}

pub struct Block {
    pub header: [u8; 80],
    pub txs: Vec<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Unspent {
    pub sats: i64,
    pub script: Vec<u8>,
    pub height: u32,
}

pub struct Chain {
    pub blocks: Vec<Block>,
    pub signed: Vec<Signed>,
    /// The time it is. The next block is not older.
    pub clock: u32,
    branch: u32,
    utxo: BTreeMap<Point, Unspent>,
    /// What spent each output, in the best chain.
    pub spent: BTreeMap<Point, Id>,
    /// Height and position of each transaction in the best chain.
    pub mined: BTreeMap<Id, (u32, usize)>,
}

impl Chain {
    pub fn new(time: u32) -> Self {
        let mut c = Chain {
            blocks: vec![],
            signed: vec![],
            clock: time,
            branch: 0,
            utxo: BTreeMap::new(),
            spent: BTreeMap::new(),
            mined: BTreeMap::new(),
        };
        c.push(vec![], time);
        c
    }

    pub fn height(&self) -> u32 {
        self.blocks.len() as u32 - 1
    }

    pub fn time(&self) -> u32 {
        Header(&self.blocks.last().unwrap().header).time()
    }

    pub fn unspent(&self) -> &BTreeMap<Point, Unspent> {
        &self.utxo
    }

    pub fn sign(&mut self, tx: Tx, csv: u32) {
        if !self.signed.iter().any(|s| s.tx == tx) {
            self.signed.push(Signed { tx, csv });
        }
    }

    fn valid(&self, s: &Signed, taken: &BTreeSet<Point>) -> bool {
        let mut worth = 0i64;
        for (i, o) in s.tx.inputs.iter().enumerate() {
            if taken.contains(o) || self.spent.contains_key(o) {
                return false;
            }
            if o.0[..24] == OUTSIDE {
                worth = i64::MAX / 2;
                continue;
            }
            let Some(u) = self.utxo.get(o) else {
                return false;
            };
            if i == 0 && self.height() + 1 < u.height + s.csv {
                return false;
            }
            worth += u.sats;
        }
        worth >= s.tx.outputs.iter().map(|o| o.0).sum()
    }

    /// Everything a miner could put in the next block, conflicts included.
    pub fn minable(&self) -> Vec<Tx> {
        let none = BTreeSet::new();
        self.signed
            .iter()
            .filter(|s| self.valid(s, &none))
            .map(|s| s.tx.clone())
            .collect()
    }

    /// Mines a block with those of `wanted` that are valid together.
    pub fn mine(&mut self, wanted: &[Tx]) {
        let (mut taken, mut txs) = (BTreeSet::new(), vec![]);
        for t in wanted {
            let s = self.signed.iter().find(|s| s.tx == *t).unwrap();
            if self.valid(s, &taken) {
                taken.extend(t.inputs.iter().copied());
                txs.push(t.clone());
            }
        }
        self.push(txs, self.clock.max(self.time() + 600));
    }

    fn push(&mut self, txs: Vec<Tx>, time: u32) {
        let height = self.blocks.len() as u32;
        let mut tag = [0u8; 32];
        tag[..4].copy_from_slice(&height.to_le_bytes());
        tag[4..8].copy_from_slice(&self.branch.to_le_bytes());
        let coinbase = Tx::new(vec![(tag, u32::MAX)], vec![(50, vec![0x51, 0x20, 0xaa])]);
        let all: Vec<Tx> = std::iter::once(coinbase).chain(txs).collect();
        let raws: Vec<Vec<u8>> = all.iter().map(Tx::raw).collect();

        let mut header = [0u8; 80];
        header[..4].copy_from_slice(&self.branch.to_le_bytes());
        if let Some(b) = self.blocks.last() {
            header[4..36].copy_from_slice(&twice(&b.header));
        }
        header[36..68].copy_from_slice(&branch(&raws, 0).0);
        header[68..72].copy_from_slice(&time.to_le_bytes());
        header[72..76].copy_from_slice(&BITS.to_le_bytes());
        let target = target_from_bits(BITS).unwrap();
        let mut nonce = 0u32;
        while U256::from_le_bytes(&Header(&header).hash(&Native)) > target {
            nonce += 1;
            header[76..].copy_from_slice(&nonce.to_le_bytes());
        }
        for (i, t) in all.iter().enumerate().skip(1) {
            let id = t.id();
            for o in &t.inputs {
                self.utxo.remove(o);
                self.spent.insert(*o, id);
            }
            for (n, (sats, script)) in t.outputs.iter().enumerate() {
                self.utxo.insert(
                    (id, n as u32),
                    Unspent {
                        sats: *sats,
                        script: script.clone(),
                        height,
                    },
                );
            }
            self.mined.insert(id, (height, i));
        }
        self.blocks.push(Block { header, txs: raws });
    }

    /// Drops the last `depth` blocks and what they did.
    pub fn rewind(&mut self, depth: u32) {
        let keep = self.blocks.len() - depth as usize;
        let kept: Vec<Block> = self.blocks.drain(..).take(keep).collect();
        self.branch += 1;
        self.utxo.clear();
        self.spent.clear();
        self.mined.clear();
        for (height, b) in kept.iter().enumerate() {
            for (i, raw) in b.txs.iter().enumerate().skip(1) {
                let t = Tx::read(raw);
                let id = t.id();
                for o in &t.inputs {
                    self.utxo.remove(o);
                    self.spent.insert(*o, id);
                }
                for (n, (sats, script)) in t.outputs.iter().enumerate() {
                    let u = Unspent {
                        sats: *sats,
                        script: script.clone(),
                        height: height as u32,
                    };
                    self.utxo.insert((id, n as u32), u);
                }
                self.mined.insert(id, (height as u32, i));
            }
        }
        self.blocks = kept;
    }

    pub fn confirmations(&self, id: &Id) -> u32 {
        self.mined.get(id).map_or(0, |(h, _)| self.height() + 1 - h)
    }

    /// Height, header, position and Merkle branch of a mined transaction.
    pub fn proof(&self, id: &Id) -> (u32, [u8; 80], u32, Vec<u8>) {
        let (height, i) = self.mined[id];
        let b = &self.blocks[height as usize];
        (height, b.header, i as u32, branch(&b.txs, i).1)
    }
}

/// Merkle root, and the branch of leaf `i` with every sibling hashed once.
fn branch(txs: &[Vec<u8>], mut i: usize) -> (Id, Vec<u8>) {
    let mut half: Vec<Id> = txs.iter().map(|t| once(t)).collect();
    let mut out = vec![];
    while half.len() > 1 {
        if half.len() % 2 == 1 {
            half.push(*half.last().unwrap());
        }
        out.extend_from_slice(&half[i ^ 1]);
        half = half
            .chunks(2)
            .map(|p| once(&[once(&p[0]), once(&p[1])].concat()))
            .collect();
        i /= 2;
    }
    (once(&half[0]), out)
}
