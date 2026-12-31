//! What the contracts want to see of Bitcoin: that a transaction is in a block, and, on a signet, that the block is
//! signed.

use bitcoin::{Block, BlockHash, Transaction, Txid, consensus, hashes::Hash, secp256k1};
use toketoke_bitcoin::{
    hash::{H256, Native, Sha256, node, sha256d},
    header::Header,
    signet::{self, block_signature, signer_allowed},
};

use super::{Chain, Error, Result};

pub use signet::DEFAULT_CHALLENGE;

/// Proof that a transaction is in the block at `height`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inclusion {
    pub height: u32,
    pub header: [u8; 80],
    pub index: u32,
    /// The *single* SHA-256 of each sibling's preimage, from the leaf up. The contract hashes it once more, which
    /// keeps a 64-byte transaction from passing for an inner node.
    pub siblings: Vec<u8>,
}

/// What the light client wants to know about a signet block next to its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockSig {
    /// Without witness data.
    pub coinbase: Vec<u8>,
    pub siblings: Vec<u8>,
    pub recovery_id: u32,
}

/// Arguments of `submit`: the headers after block `parent`, end to end.
#[derive(Clone, Debug)]
pub struct HeaderBatch {
    pub parent: u32,
    pub headers: Vec<u8>,
    /// One per header on a signet, none elsewhere.
    pub signatures: Vec<BlockSig>,
}

fn bad(what: &str, reason: impl ToString) -> Error {
    Error::Unanswered {
        what: what.into(),
        reason: reason.to_string(),
    }
}

/// The transaction without its witnesses: what its id is the hash of, and what the contracts read.
pub fn stripped(tx: &Transaction) -> Vec<u8> {
    let mut tx = tx.clone();
    for input in &mut tx.input {
        input.witness.clear();
    }
    consensus::serialize(&tx)
}

pub fn parse_tx(raw: &[u8]) -> Result<Transaction> {
    consensus::deserialize(raw).map_err(|e| bad("transaction", e))
}

/// Reads a block and checks that it is the one asked for and that its transactions are the ones its header names.
async fn block<C: Chain>(chain: &C, hash: &BlockHash) -> Result<Block> {
    let raw = chain.raw_block(hash).await?;
    let block: Block = consensus::deserialize(&raw).map_err(|e| bad("block", e))?;
    if block.block_hash() != *hash || !block.check_merkle_root() {
        return Err(bad("block", "not the block that was asked for"));
    }
    Ok(block)
}

fn ids(block: &Block) -> Vec<H256> {
    block
        .txdata
        .iter()
        .map(|t| t.compute_txid().to_byte_array())
        .collect()
}

/// `None` while the transaction is not in a block of the best chain.
pub async fn inclusion<C: Chain>(chain: &C, txid: &Txid) -> Result<Option<Inclusion>> {
    let Some(Some(height)) = chain.tx_height(txid).await? else {
        return Ok(None);
    };
    let hash = chain.block_hash(height).await?;
    let block = block(chain, &hash).await?;
    let ids = ids(&block);
    let index = ids
        .iter()
        .position(|id| *id == txid.to_byte_array())
        .ok_or_else(|| bad("block", "moved"))?;
    let sibling = stripped(&block.txdata[(index ^ 1).min(ids.len() - 1)]);
    let siblings = half_branch(&ids, index, &sibling);
    let header = consensus::serialize(&block.header)
        .try_into()
        .map_err(|_| bad("block", "header"))?;
    let index = u32::try_from(index).map_err(|_| bad("block", "too many transactions"))?;
    Ok(Some(Inclusion {
        height,
        header,
        index,
        siblings,
    }))
}

/// Merkle branch of leaf `index` with every sibling as a single SHA-256. `sibling_tx` is the stripped transaction next
/// to the leaf (the leaf's own when it is the odd one out), everything above needs only the ids.
fn half_branch(txids: &[H256], index: usize, sibling_tx: &[u8]) -> Vec<u8> {
    let mut level = txids.to_vec();
    let mut half: Vec<H256> = Vec::new();
    let (mut i, mut branch) = (index, Vec::new());
    while level.len() > 1 {
        let sib = (i ^ 1).min(level.len() - 1);
        let h = if half.is_empty() {
            Native.sha256(sibling_tx)
        } else {
            half[sib]
        };
        branch.extend_from_slice(&h);
        if level.len() % 2 == 1
            && let Some(last) = level.last().copied()
        {
            level.push(last);
        }
        half = level
            .chunks(2)
            .map(|p| Native.sha256(&[p[0], p[1]].concat()))
            .collect();
        level = level
            .chunks(2)
            .map(|p| node(&Native, &p[0], &p[1]))
            .collect();
        i /= 2;
    }
    branch
}

/// The usual branch of the coinbase, siblings double hashed.
fn coinbase_branch(txids: &[H256]) -> Vec<u8> {
    let mut level = txids.to_vec();
    let mut branch = Vec::new();
    while level.len() > 1 {
        if level.len() % 2 == 1
            && let Some(last) = level.last().copied()
        {
            level.push(last);
        }
        branch.extend_from_slice(&level[1]);
        level = level
            .chunks(2)
            .map(|p| node(&Native, &p[0], &p[1]))
            .collect();
    }
    branch
}

fn signature(block: &Block, header: &[u8], challenge: &[u8]) -> Result<BlockSig> {
    let coinbase = block.txdata.first().ok_or_else(|| bad("block", "empty"))?;
    let coinbase = stripped(coinbase);
    let siblings = coinbase_branch(&ids(block));
    let found = block_signature(&Native, &Header(header), &coinbase, &siblings, challenge)
        .ok_or_else(|| bad("block", "no block signature"))?;
    let secp = secp256k1::Secp256k1::verification_only();
    let digest = secp256k1::Message::from_digest(found.digest);
    for id in [0u8, 1] {
        let recovery =
            secp256k1::ecdsa::RecoveryId::from_i32(id.into()).map_err(|e| bad("block", e))?;
        let signature =
            secp256k1::ecdsa::RecoverableSignature::from_compact(&found.signature, recovery)
                .map_err(|e| bad("block", e))?;
        let Ok(key) = secp.recover_ecdsa(&digest, &signature) else {
            continue;
        };
        if signer_allowed(&key.serialize_uncompressed(), challenge) {
            // The contract recovers with the signature it parsed, whose `s` it may have had to flip.
            return Ok(BlockSig {
                coinbase,
                siblings,
                recovery_id: id.into(),
            });
        }
    }
    Err(bad("block", "not signed by the signet operators"))
}

/// Up to `count` headers after block `parent`, with their signatures if `challenge` is that of a signet.
pub async fn headers<C: Chain>(
    chain: &C,
    parent: u32,
    count: u32,
    challenge: Option<&[u8]>,
) -> Result<HeaderBatch> {
    let tip = chain.tip().await?.height;
    let mut batch = HeaderBatch {
        parent,
        headers: Vec::new(),
        signatures: Vec::new(),
    };
    for height in parent.saturating_add(1)..=tip.min(parent.saturating_add(count)) {
        let hash = chain.block_hash(height).await?;
        match challenge {
            Some(challenge) => {
                let block = block(chain, &hash).await?;
                let header = consensus::serialize(&block.header);
                batch
                    .signatures
                    .push(signature(&block, &header, challenge)?);
                batch.headers.extend_from_slice(&header);
            }
            None => batch.headers.extend_from_slice(&chain.header(&hash).await?),
        }
    }
    Ok(batch)
}

/// Hash of a serialized header, as the chain names the block.
pub fn header_hash(header: &[u8; 80]) -> BlockHash {
    BlockHash::from_byte_array(sha256d(&Native, header))
}

#[cfg(test)]
mod tests {
    use super::*;
    use toketoke_bitcoin::merkle::{root_from_half_hashed, root_from_plain};

    #[test]
    fn both_branches_fold_to_the_root() {
        for n in 1..20usize {
            let txs: Vec<Vec<u8>> = (0..n).map(|i| vec![u8::try_from(i).unwrap(); 70]).collect();
            let ids: Vec<H256> = txs.iter().map(|t| sha256d(&Native, t)).collect();
            let root = root_from_plain(&Native, &ids[0], 0, &coinbase_branch(&ids));
            for i in 0..n {
                let branch = half_branch(&ids, i, &txs[(i ^ 1).min(n - 1)]);
                let index = u32::try_from(i).unwrap();
                assert_eq!(
                    root_from_half_hashed(&Native, &ids[i], index, &branch),
                    root
                );
            }
        }
    }
}
