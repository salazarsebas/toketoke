//! Reads the public signet. Run with `cargo test -p toketoke-chains -- --ignored`.
#![allow(clippy::unwrap_used)]

use toketoke_bitcoin::{hash::Native, header::Header, merkle::root_from_half_hashed};
use toketoke_chains::btc::{Chain, Esplora, bitcoin::hashes::Hash, proof};

const SERVERS: [&str; 2] = [
    "https://mempool.space/signet/api",
    "https://blockstream.info/signet/api",
];

#[tokio::test]
#[ignore = "needs the public signet"]
async fn headers_signatures_and_proofs_of_real_blocks() {
    let mut hashes = Vec::new();
    for url in SERVERS {
        let chain = Esplora::new(url);
        let parent = chain.tip().await.unwrap().height - 6;
        hashes.push(chain.block_hash(parent).await.unwrap());

        let batch = proof::headers(&chain, parent, 3, Some(&proof::DEFAULT_CHALLENGE))
            .await
            .unwrap();
        assert_eq!(
            (batch.headers.len(), batch.signatures.len()),
            (240, 3),
            "{url}"
        );

        let block = chain.block_hash(parent + 1).await.unwrap();
        let raw = chain.raw_block(&block).await.unwrap();
        let block: toketoke_chains::btc::bitcoin::Block =
            toketoke_chains::btc::bitcoin::consensus::deserialize(&raw).unwrap();
        let txid = block.txdata.last().unwrap().compute_txid();
        let found = proof::inclusion(&chain, &txid).await.unwrap().unwrap();
        let root =
            root_from_half_hashed(&Native, &txid.to_byte_array(), found.index, &found.siblings);
        assert_eq!(root, Some(Header(&found.header).merkle_root()), "{url}");
        println!(
            "{url}: height {}, {} transactions, three signed headers",
            found.height,
            block.txdata.len()
        );
    }
    hashes.sort();
    hashes.dedup();
    assert!(hashes.len() <= 2);
}
