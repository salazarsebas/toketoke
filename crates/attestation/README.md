# toketoke-attestation

[![crates.io](https://img.shields.io/crates/v/toketoke-attestation)](https://crates.io/crates/toketoke-attestation) [![docs.rs](https://img.shields.io/docsrs/toketoke-attestation)](https://docs.rs/toketoke-attestation)

The messages that the guardians of a bridge sign: "these coins arrived, create the tokens", "these tokens are gone, pay the coins", "these are the new guardians". Each is a typed structure, hashed as [EIP-712](https://eips.ethereum.org/EIPS/eip-712) prescribes, so a contract on any chain with Keccak-256 can compute the same 32 bytes.

[toketoke](https://github.com/salazarsebas/toketoke) signs with it between Stellar and other networks. A signature can never be used in another place than the one it was made for, because every message names

- the action, so that an order to create tokens is never an order to pay coins,
- the event it answers: network, contract, id and index,
- the network and the contract that may act on it,
- asset, amount and recipient,
- the set of guardians, and the second in which it expires.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/attestation-reuse-dark.svg">
  <img src="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/attestation-reuse.svg" alt="A table of what somebody could try with a signature, and the field of the message that stops it: another contract, another action, another deposit, coin, amount or recipient, later guardians, a later time, a second time.">
</picture>

## How a message is made

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/attestation-message-dark.svg">
  <img src="https://raw.githubusercontent.com/salazarsebas/toketoke/main/docs/diagrams/attestation-message.svg" alt="The fields of a transfer are hashed with Keccak-256 and joined with the domain into a digest of 32 bytes, as EIP-712 prescribes. secp256k1 keys sign the digest itself, ed25519 keys sign its SEP-53 form.">
</picture>

## Example

```rust
use toketoke_attestation::{Action, SourceEvent, Transfer, asset_id, ed25519_message};

let bitcoin = [0xb1; 32];
let stellar = [0x57; 32];
let mut amount = [0; 32];
amount[24..].copy_from_slice(&250_000u64.to_be_bytes());

let transfer = Transfer {
    action: Action::Mint,
    source: SourceEvent { network: bitcoin, emitter: [1; 32], id: [2; 32], index: 0 },
    destination_network: stellar,
    destination_contract: [3; 32],
    asset: asset_id(bitcoin, b""),
    amount,
    recipient: vec![4; 32],
    guardian_set: 1,
    expiry: 1_800_000_000,
};

// What a secp256k1 key signs, and what `ecrecover` takes.
let digest = transfer.digest();
// What an ed25519 key signs: the same digest in the form of Stellar's SEP-53.
let message = ed25519_message(&digest);

// The same event always has the same key, whoever attests it and whenever.
assert_eq!(transfer.source.key(), SourceEvent { network: bitcoin, emitter: [1; 32], id: [2; 32], index: 0 }.key());
# assert_ne!(digest, message);
```

The crate computes messages. It holds no keys, signs nothing and checks no signature.

## Vectors

`vectors/attestation-v1.json` has every type string, its hash and complete examples, made with another EIP-712 implementation. Test an implementation in another language against it.

## State

The messages are in use on test networks, and the contracts that check them are immutable, so version 1 of the format will not change. The code was reviewed by its authors with the help of AI tools. **Nobody independent has audited it.** Do not guard real money with it before somebody has.

Versions follow [semantic versioning](https://semver.org): another hash for the same input is a breaking change, also when every signature stays the same. A vulnerability is reported as described in [SECURITY.md](https://github.com/salazarsebas/toketoke/blob/main/SECURITY.md).

Apache-2.0.
