# toketoke-bitcoin

[![crates.io](https://img.shields.io/crates/v/toketoke-bitcoin)](https://crates.io/crates/toketoke-bitcoin) [![docs.rs](https://img.shields.io/docsrs/toketoke-bitcoin)](https://docs.rs/toketoke-bitcoin)

What a smart contract needs to know about Bitcoin, in Rust without `std` and without a single allocation: headers and difficulty, Merkle branches, transactions, the block signatures of signet, the scripts of a vault, and payouts that anybody can compute again.

[toketoke](https://github.com/salazarsebas/toketoke) uses it on both sides of its bridge. Its contracts on Stellar check Bitcoin with it, and the programs around them use the same code to compute the same addresses and transactions, so that nobody has to be believed. It is not tied to Stellar: SHA-256 comes from outside, through a trait with one method.

| Module | What it does |
| --- | --- |
| `header` | Reads the 80 bytes, checks work, computes the target of the next period |
| `merkle` | Folds a Merkle branch. The safe form cannot be fooled by a transaction of 64 bytes (CVE-2017-12842) |
| `tx` | Walks inputs and outputs of a transaction without copying it, and refuses a malformed one |
| `signet` | Finds and prepares the block signature of BIP 325 |
| `script` | Witness scripts of a vault with two groups and a recovery path, and of deposit addresses with a way back |
| `payout` | Writes a payout byte by byte and computes its size |
| `u256` | The arithmetic that difficulty needs |

## Example

Is this the second transaction of block 100,000? A Merkle branch and the header answer that.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-proof-dark.svg">
  <img src="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-proof.svg" alt="Block 100,000 has four transactions. The hash of transaction 1 and two given hashes lead to the Merkle root, which has to equal the one in the header of 80 bytes.">
</picture>

```rust
use toketoke_bitcoin::{hash::{Native, Sha256}, header::Header, merkle, tx::Tx};

/// Explorers write hashes backwards.
fn hash(text: &str) -> [u8; 32] {
    let mut bytes: [u8; 32] = hex::decode(text).unwrap().try_into().unwrap();
    bytes.reverse();
    bytes
}

let header = hex::decode(concat!(
    "0100000050120119172a610421a6c3011dd330d9df07b63616c2cc1f1cd00200",
    "000000006657a9252aacd5c0b2940996ecff952228c3067cc38d4885efb5a4ac",
    "4247e9f337221b4d4c86041b0f2b5710",
)).unwrap();
let header = Header(&header);

let txid = hash("fff2525b8931402dd09222c50775608f75787bd2b87e56995a7bdd30f79702c4");
let siblings = [
    hash("8c14f0db3df150123e6f3dbbf30f8b955a8249b62ac1d1ff16284aefa3d06d87"),
    hash("8e30899078ca1813be036a073bbf80b86cdddde1c96e9e9c99e9e3782df4ae49"),
];

let root = merkle::root_from_plain(&Native, &txid, 1, &siblings.concat());
assert_eq!(root, Some(header.merkle_root()));
assert_eq!(
    header.hash(&Native),
    hash("000000000003ba27aa200b1cecaad478d2b00432346c3f1f3986da1afd33e506"),
);
```

`root_from_plain` shows the idea. A contract that hands out money should use `root_from_half_hashed`, which takes each sibling one hash earlier: read the documentation of the module for the attack that this stops.

## Scripts and payouts

`script` builds the two kinds of address that a vault needs. Anybody can compute a deposit address again from the public keys and the recipient, so nobody has to be believed when they show one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-scripts-dark.svg">
  <img src="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-scripts.svg" alt="The spending conditions of a deposit address and of the vault: 5 of 7 operators with 2 of 3 co-signers, the way back for the depositor, and the recovery path.">
</picture>

`payout` writes the transaction that pays out of the vault. Contract, server and every signer compute it on their own from the same coins and payees, and arrive at the same bytes and the same id.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-payout-dark.svg">
  <img src="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/bitcoin-payout.svg" alt="Coins, payees and what goes back to the vault become a transaction of version 3 with an anchor of 0 satoshis. Its id is known before anybody signs.">
</picture>

## Features

`native` brings `Native`, a SHA-256 in Rust, for programs that have no host to ask. Without it the crate has no dependencies.

## State

The code runs in contracts on test networks. It is tested against vectors from Bitcoin Core and against a real regtest node, and it was reviewed by its authors with the help of AI tools. **Nobody independent has audited it.** Do not guard real money with it before somebody has.

Versions follow [semantic versioning](https://semver.org): another address, transaction or hash for the same input is a breaking change, also when every signature stays the same. A vulnerability is reported as described in [SECURITY.md](https://github.com/salazarsebas/toketoke/blob/main/SECURITY.md).

Apache-2.0.
