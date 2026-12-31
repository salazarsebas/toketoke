//! Bitcoin light client.
//!
//! Follows the chain with the most accumulated work from a checkpoint fixed at
//! deployment. Nobody has special rights: there is no administrator, no upgrade
//! and no list of who may submit.
//!
//! What it checks for each header: link to the parent, proof of work, exact
//! difficulty including the two-week adjustment, median time past, two-hour
//! future limit and, on a signet, the BIP 325 block signature.
//! What it cannot check: whether the block's transactions are valid. Only the
//! cost of producing the work stands behind that.
//!
//! A competing branch is submitted in one call that starts at the fork point.
//! It replaces the stored blocks if and only if it carries more work, so there
//! is never a half-finished reorganization in storage.
#![no_std]

use soroban_sdk::{
    Bytes, BytesN, Env, Vec, contract, contracterror, contractevent, contractimpl, contracttype,
    panic_with_error,
};
use toketoke_bitcoin::hash::{H256, Sha256};
use toketoke_bitcoin::header::{HEADER_LEN, Header, PERIOD, retarget, target_from_bits, work};
use toketoke_bitcoin::u256::U256;
use toketoke_bitcoin::{merkle, signet};

/// Host SHA-256 for the shared primitives.
pub struct Host<'a>(pub &'a Env);

impl Sha256 for Host<'_> {
    fn sha256(&self, data: &[u8]) -> H256 {
        self.0
            .crypto()
            .sha256(&Bytes::from_slice(self.0, data))
            .to_array()
    }
}

const HEADER_BYTES: u32 = 80;
/// Seconds a block may be ahead of the clock.
const MAX_AHEAD: u64 = 7_200;
/// Sixty days of five seconds each.
const KEEP_LEDGERS: u32 = 17_280 * 60;
/// Why nothing in the instance can be missing.
const SET: &str = "the constructor stored it";

/// Numbered from 400, apart from the other contracts.
#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    BadLength = 401,
    UnknownBlock = 402,
    NotLinked = 403,
    WrongDifficulty = 404,
    NotEnoughWork = 405,
    TimeTooOld = 406,
    TimeTooNew = 407,
    NotBetter = 408,
    BadBlockSignature = 409,
    WrongHeader = 410,
    NotInBlock = 411,
    BadCheckpoint = 412,
}

#[contracttype]
#[derive(Clone)]
pub struct Params {
    pub pow_limit_bits: u32,
    /// False only on regtest.
    pub retarget: bool,
    /// Signet challenge script, empty on networks secured by work.
    pub challenge: Bytes,
}

/// Difficulty period: its target and the time of its first block.
#[contracttype]
#[derive(Clone)]
pub struct Period {
    pub bits: u32,
    pub first_time: u32,
}

#[contracttype]
#[derive(Clone)]
pub struct State {
    pub height: u32,
    pub hash: BytesN<32>,
    /// Work since the checkpoint, in expected hashes.
    pub work: u128,
    pub time: u32,
    pub period: Period,
    pub previous_period: Period,
}

#[contracttype]
#[derive(Clone)]
pub struct BlockSig {
    pub coinbase: Bytes,
    pub siblings: Bytes,
    pub recovery_id: u32,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inclusion {
    pub hash: BytesN<32>,
    pub confirmations: u32,
    /// Work from this block to the tip, both included.
    pub work: u128,
    /// Timestamp of the tip, so a caller can refuse a stale client.
    pub tip_time: u32,
}

#[contracttype]
enum Key {
    Params,
    State,
    Base,
    Block(u32),
}

#[contractevent(topics = ["tip"])]
pub struct NewTip {
    pub height: u32,
    pub hash: BytesN<32>,
    pub work: u128,
}

#[contractevent(topics = ["reorg"])]
pub struct Reorg {
    pub fork_height: u32,
    pub old_height: u32,
    pub old_hash: BytesN<32>,
}

/// One stored block: hash, time, cumulative work. 52 bytes.
struct Block {
    hash: H256,
    time: u32,
    work: u128,
}

fn state(env: &Env) -> State {
    env.storage().instance().get(&Key::State).expect(SET)
}

fn load(env: &Env, height: u32) -> Option<Block> {
    let raw: BytesN<52> = env.storage().persistent().get(&Key::Block(height))?;
    let raw = raw.to_array();
    let mut b = Block {
        hash: [0; 32],
        time: 0,
        work: 0,
    };
    b.hash.copy_from_slice(&raw[..32]);
    b.time = u32::from_be_bytes([raw[32], raw[33], raw[34], raw[35]]);
    let mut w = [0u8; 16];
    w.copy_from_slice(&raw[36..]);
    b.work = u128::from_be_bytes(w);
    Some(b)
}

fn save(env: &Env, height: u32, b: &Block) {
    let mut raw = [0u8; 52];
    raw[..32].copy_from_slice(&b.hash);
    raw[32..36].copy_from_slice(&b.time.to_be_bytes());
    raw[36..].copy_from_slice(&b.work.to_be_bytes());
    env.storage()
        .persistent()
        .set(&Key::Block(height), &BytesN::from_array(env, &raw));
}

/// Target and work of a period; work is computed once per period per call.
fn limits(env: &Env, bits: u32) -> (U256, u128) {
    let Some(t) = target_from_bits(bits) else {
        panic_with_error!(env, Error::WrongDifficulty)
    };
    let w = work(&t);
    if w.0[2] | w.0[3] != 0 {
        panic_with_error!(env, Error::WrongDifficulty)
    }
    (t, u128::from(w.0[1]) << 64 | u128::from(w.0[0]))
}

fn median(times: &[u32]) -> u32 {
    let mut t = [0u32; 11];
    let n = times.len();
    t[..n].copy_from_slice(times);
    t[..n].sort_unstable();
    t[n / 2]
}

fn header_at(headers: &Bytes, i: u32) -> [u8; HEADER_LEN] {
    let mut raw = [0u8; HEADER_LEN];
    let at = i * HEADER_BYTES;
    headers
        .slice(at..at + HEADER_BYTES)
        .copy_into_slice(&mut raw);
    raw
}

fn check_signature(env: &Env, h: &Header, challenge: &Bytes, sig: Option<BlockSig>) {
    let Some(sig) = sig else {
        panic_with_error!(env, Error::BadBlockSignature)
    };
    let mut coinbase = [0u8; signet::MAX_COINBASE];
    let mut siblings = [0u8; 32 * 16];
    let mut script = [0u8; 71];
    let (cl, sl) = (sig.coinbase.len() as usize, sig.siblings.len() as usize);
    if cl > coinbase.len() || sl > siblings.len() || challenge.len() != 71 {
        panic_with_error!(env, Error::BadBlockSignature)
    }
    sig.coinbase.copy_into_slice(&mut coinbase[..cl]);
    sig.siblings.copy_into_slice(&mut siblings[..sl]);
    challenge.copy_into_slice(&mut script);
    let Some(s) = signet::block_signature(&Host(env), h, &coinbase[..cl], &siblings[..sl], &script)
    else {
        panic_with_error!(env, Error::BadBlockSignature)
    };
    let point = env.crypto_hazmat().secp256k1_recover(
        &BytesN::from_array(env, &s.digest),
        &BytesN::from_array(env, &s.signature),
        sig.recovery_id,
    );
    if !signet::signer_allowed(&point.to_array(), &script) {
        panic_with_error!(env, Error::BadBlockSignature)
    }
}

#[contract]
pub struct BitcoinClient;

#[contractimpl]
impl BitcoinClient {
    /// `headers` are the checkpoint block preceded by the ten blocks before it
    /// (or just the genesis block), the first one at `start_height`. `period` is
    /// the difficulty period of the checkpoint. This is the one thing a user has
    /// to verify against a node of their own; everything after it is checked.
    pub fn __constructor(
        env: Env,
        params: Params,
        start_height: u32,
        headers: Bytes,
        period: Period,
    ) {
        let n = headers.len() / HEADER_BYTES;
        if !headers.len().is_multiple_of(HEADER_BYTES)
            || n == 0
            || n > 11
            || (n < 11 && start_height != 0)
        {
            panic_with_error!(&env, Error::BadCheckpoint)
        }
        let height = start_height + n - 1;
        // The previous period's data is unknown here, so the oldest accepted
        // fork point must share the checkpoint's period.
        if params.retarget && height / PERIOD != start_height / PERIOD {
            panic_with_error!(&env, Error::BadCheckpoint)
        }
        let (target, _) = limits(&env, period.bits);
        let mut prev: Option<H256> = None;
        let mut last_time = 0;
        for i in 0..n {
            let raw = header_at(&headers, i);
            let h = Header(&raw);
            let hash = h.hash(&Host(&env));
            last_time = h.time();
            if prev.is_some_and(|p| p != h.prev())
                || U256::from_le_bytes(&hash) > target
                || h.bits() != period.bits
            {
                panic_with_error!(&env, Error::BadCheckpoint)
            }
            save(
                &env,
                start_height + i,
                &Block {
                    hash,
                    time: h.time(),
                    work: 0,
                },
            );
            prev = Some(hash);
        }
        let s = env.storage().instance();
        s.set(&Key::Params, &params);
        s.set(&Key::Base, &height);
        s.set(
            &Key::State,
            &State {
                height,
                hash: BytesN::from_array(&env, &prev.expect("at least one header")),
                work: 0,
                time: last_time,
                previous_period: period.clone(),
                period,
            },
        );
    }

    /// Appends `headers` (80 bytes each) after the stored block at `parent`.
    /// Anybody may call it. Fails without effect unless the result has more
    /// work than the current tip.
    pub fn submit(env: Env, parent: u32, headers: Bytes, signatures: Vec<BlockSig>) -> u32 {
        let store = env.storage().instance();
        let params: Params = store.get(&Key::Params).expect(SET);
        let old = state(&env);
        let base: u32 = store.get(&Key::Base).expect(SET);
        let n = headers.len() / HEADER_BYTES;
        if n == 0 || !headers.len().is_multiple_of(HEADER_BYTES) {
            panic_with_error!(&env, Error::BadLength)
        }
        if parent > old.height || parent < base {
            panic_with_error!(&env, Error::UnknownBlock)
        }

        // Times of the eleven blocks up to the parent, oldest first.
        let mut times = [0u32; 11];
        let mut known = 0;
        let mut prev = Block {
            hash: [0; 32],
            time: 0,
            work: 0,
        };
        for h in parent.saturating_sub(10)..=parent {
            prev = load(&env, h).expect("ten blocks before the oldest parent are stored");
            times[known] = prev.time;
            known += 1;
        }

        let (mut period, mut previous_period) =
            if parent / PERIOD == old.height / PERIOD || !params.retarget {
                (old.period.clone(), old.previous_period.clone())
            } else if parent / PERIOD + 1 == old.height / PERIOD {
                (old.previous_period.clone(), old.previous_period.clone())
            } else {
                panic_with_error!(&env, Error::UnknownBlock)
            };
        let (mut target, mut block_work) = limits(&env, period.bits);
        // Whoever starts below the tip may only repeat blocks that are known.
        let next = if parent < old.height {
            load(&env, parent + 1)
        } else {
            None
        };
        let now = env.ledger().timestamp();

        for i in 0..n {
            let height = parent + 1 + i;
            let raw = header_at(&headers, i);
            let h = Header(&raw);
            if h.prev() != prev.hash {
                panic_with_error!(&env, Error::NotLinked)
            }
            if params.retarget && height.is_multiple_of(PERIOD) {
                let Some(bits) = retarget(
                    period.bits,
                    period.first_time,
                    prev.time,
                    params.pow_limit_bits,
                ) else {
                    panic_with_error!(&env, Error::WrongDifficulty)
                };
                previous_period = period;
                period = Period {
                    bits,
                    first_time: h.time(),
                };
                (target, block_work) = limits(&env, bits);
            }
            if h.bits() != period.bits {
                panic_with_error!(&env, Error::WrongDifficulty)
            }
            let hash = h.hash(&Host(&env));
            if U256::from_le_bytes(&hash) > target {
                panic_with_error!(&env, Error::NotEnoughWork)
            }
            if h.time() <= median(&times[..known]) {
                panic_with_error!(&env, Error::TimeTooOld)
            }
            if u64::from(h.time()) > now + MAX_AHEAD {
                panic_with_error!(&env, Error::TimeTooNew)
            }
            if !params.challenge.is_empty() {
                check_signature(&env, &h, &params.challenge, signatures.get(i));
            }
            prev = Block {
                hash,
                time: h.time(),
                work: prev.work + block_work,
            };
            save(&env, height, &prev);
            if known == 11 {
                times.copy_within(1.., 0);
                known = 10;
            }
            times[known] = prev.time;
            known += 1;
        }

        if prev.work <= old.work {
            panic_with_error!(&env, Error::NotBetter)
        }
        let height = parent + n;
        let hash = BytesN::from_array(&env, &prev.hash);
        let first = Header(&header_at(&headers, 0)).hash(&Host(&env));
        if next.is_some_and(|b| b.hash != first) {
            Reorg {
                fork_height: parent,
                old_height: old.height,
                old_hash: old.hash,
            }
            .publish(&env);
        }
        NewTip {
            height,
            hash: hash.clone(),
            work: prev.work,
        }
        .publish(&env);
        store.set(
            &Key::State,
            &State {
                height,
                hash,
                work: prev.work,
                time: prev.time,
                period,
                previous_period,
            },
        );
        store.extend_ttl(KEEP_LEDGERS / 2, KEEP_LEDGERS);
        height
    }

    /// Checks that `txid` is transaction `index` of the best-chain block at
    /// `height`. `header` is that block's 80-byte header and `siblings` the
    /// Merkle branch with every node as a single SHA-256 (see `merkle`).
    pub fn verify(
        env: Env,
        height: u32,
        header: BytesN<80>,
        txid: BytesN<32>,
        index: u32,
        siblings: Bytes,
    ) -> Inclusion {
        let state = state(&env);
        let block = if height <= state.height {
            load(&env, height)
        } else {
            None
        };
        let Some(block) = block else {
            panic_with_error!(&env, Error::UnknownBlock)
        };
        let header = header.to_array();
        let h = Header(&header);
        if h.hash(&Host(&env)) != block.hash {
            panic_with_error!(&env, Error::WrongHeader)
        }
        let mut branch = [0u8; 32 * 16];
        let len = siblings.len() as usize;
        if len > branch.len() {
            panic_with_error!(&env, Error::BadLength)
        }
        siblings.copy_into_slice(&mut branch[..len]);
        let root =
            merkle::root_from_half_hashed(&Host(&env), &txid.to_array(), index, &branch[..len]);
        if root != Some(h.merkle_root()) {
            panic_with_error!(&env, Error::NotInBlock)
        }
        let (_, own) = limits(&env, h.bits());
        Inclusion {
            hash: BytesN::from_array(&env, &block.hash),
            confirmations: state.height - height + 1,
            work: state.work - block.work + own,
            tip_time: state.time,
        }
    }

    /// Hash of the best-chain block at `height`, if stored and not above the tip.
    pub fn hash_at(env: Env, height: u32) -> Option<BytesN<32>> {
        let state = state(&env);
        if height > state.height {
            return None;
        }
        load(&env, height).map(|b| BytesN::from_array(&env, &b.hash))
    }

    pub fn height(env: Env) -> u32 {
        let state = state(&env);
        state.height
    }

    pub fn tip(env: Env) -> State {
        state(&env)
    }

    pub fn params(env: Env) -> Params {
        env.storage().instance().get(&Key::Params).expect(SET)
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
mod test;
