//! Bitcoin, as an Esplora server or a node of our own reports it.
//!
//! Block hashes and txids are `bitcoin` types: they print in the reversed order that tools show and hold the internal
//! order that the contracts and the attestations use.

mod core;
mod esplora;
pub mod payout;
pub mod proof;

use std::future::Future;

pub use bitcoin;
use bitcoin::{BlockHash, OutPoint, ScriptBuf, Txid};

pub use self::core::Core;
pub use esplora::Esplora;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No answer, or none we can read.
    #[error("{what}: no usable answer: {reason}")]
    Unanswered { what: String, reason: String },
    /// The server read the request and declined it.
    #[error("{what}: declined: {reason}")]
    Declined { what: String, reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub height: u32,
    pub hash: BlockHash,
}

/// An output that paid a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    pub outpoint: OutPoint,
    pub sats: u64,
    /// `None` while it waits in the mempool.
    pub height: Option<u32>,
    /// Spent by a transaction that is mined or waiting.
    pub spent: bool,
}

pub trait Chain: Send + Sync {
    fn tip(&self) -> impl Future<Output = Result<Tip>> + Send;
    fn block_hash(&self, height: u32) -> impl Future<Output = Result<BlockHash>> + Send;
    fn header(&self, hash: &BlockHash) -> impl Future<Output = Result<[u8; 80]>> + Send;
    fn raw_block(&self, hash: &BlockHash) -> impl Future<Output = Result<Vec<u8>>> + Send;
    /// `None` if the server does not know it.
    fn raw_tx(&self, txid: &Txid) -> impl Future<Output = Result<Option<Vec<u8>>>> + Send;
    /// Height of the block of the best chain that holds it. `Some(None)` while it waits, `None` if unknown.
    fn tx_height(&self, txid: &Txid) -> impl Future<Output = Result<Option<Option<u32>>>> + Send;
    /// Whether the output exists and nothing, mined or waiting, spends it.
    fn is_unspent(&self, outpoint: &OutPoint) -> impl Future<Output = Result<bool>> + Send;
    /// Whether a transaction in a block spends the output. One that only waits can still be replaced.
    fn is_spent_in_block(&self, outpoint: &OutPoint) -> impl Future<Output = Result<bool>> + Send;
    /// What paid `script`, newest first.
    fn history(&self, script: &ScriptBuf) -> impl Future<Output = Result<Vec<Received>>> + Send;
    fn broadcast(&self, raw: &[u8]) -> impl Future<Output = Result<Txid>> + Send;
    /// A parent that pays no fee together with the child that pays for both.
    fn broadcast_package(
        &self,
        parent: &[u8],
        child: &[u8],
    ) -> impl Future<Output = Result<()>> + Send;
}

/// Either of the two, chosen by configuration.
#[derive(Clone, Debug)]
pub enum Source {
    Esplora(Esplora),
    Core(Core),
}

impl Source {
    /// `http://user:password@host:port` or one with `/wallet/<name>` is a node, anything else an Esplora server.
    pub fn from_url(url: &str) -> Self {
        match url
            .split_once("://")
            .and_then(|(_, rest)| rest.split_once('@'))
        {
            Some(_) => Source::Core(Core::new(url)),
            None => Source::Esplora(Esplora::new(url)),
        }
    }
}

macro_rules! either {
    ($self:ident, $name:ident($($arg:ident),*)) => {
        match $self {
            Source::Esplora(c) => c.$name($($arg),*).await,
            Source::Core(c) => c.$name($($arg),*).await,
        }
    };
}

impl Chain for Source {
    async fn tip(&self) -> Result<Tip> {
        either!(self, tip())
    }
    async fn block_hash(&self, height: u32) -> Result<BlockHash> {
        either!(self, block_hash(height))
    }
    async fn header(&self, hash: &BlockHash) -> Result<[u8; 80]> {
        either!(self, header(hash))
    }
    async fn raw_block(&self, hash: &BlockHash) -> Result<Vec<u8>> {
        either!(self, raw_block(hash))
    }
    async fn raw_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>> {
        either!(self, raw_tx(txid))
    }
    async fn tx_height(&self, txid: &Txid) -> Result<Option<Option<u32>>> {
        either!(self, tx_height(txid))
    }
    async fn is_unspent(&self, outpoint: &OutPoint) -> Result<bool> {
        either!(self, is_unspent(outpoint))
    }
    async fn is_spent_in_block(&self, outpoint: &OutPoint) -> Result<bool> {
        either!(self, is_spent_in_block(outpoint))
    }
    async fn history(&self, script: &ScriptBuf) -> Result<Vec<Received>> {
        either!(self, history(script))
    }
    async fn broadcast(&self, raw: &[u8]) -> Result<Txid> {
        either!(self, broadcast(raw))
    }
    async fn broadcast_package(&self, parent: &[u8], child: &[u8]) -> Result<()> {
        either!(self, broadcast_package(parent, child))
    }
}

/// Blocks on top of the one at `height`, that one included. Zero while it is not in the chain.
pub fn confirmations(tip: u32, height: Option<u32>) -> u32 {
    height.map_or(0, |h| tip.saturating_add(1).saturating_sub(h))
}
