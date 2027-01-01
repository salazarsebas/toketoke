# Vault on Starknet

Holds the STRK behind tkSTRK. Cairo contracts, made once: no owner, no upgrade, no pause. Only its
guardians can change, and only as described below.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it and its current groups, that the id was never paid and that enough may leave now.">
</picture>

## What it does

- **Deposit address.** Every commit has its own address, that of a `DepositAddress` contract which the vault would
  deploy with salt 0 and `[coin, commit high, commit low]`. Coins can be sent there before the contract exists. The
  commit is the keccak256 of an inner commit and of the address that gets a refund.
- **Sweep.** Anybody hands in `sweep` with signatures of both groups of guardians. The first time the
  vault deploys the contract, which sends all its STRK to the vault, later it calls `flush`, which only the vault may.
  The vault records what arrived as `Deposit { number, commit, units }`; the deposit id is the number. More than
  `maximum` becomes several deposits, and the last one is not left below `minimum`.
- **Refund.** Until a sweep, the coins are still their owner's: `refund(inner, refund)` gives everything at the deposit
  address to `refund`, who has to be the caller, at any time and below the minimum too. It is safe because only coins
  inside the vault are ever credited on Stellar. It works whether the contract at the address exists or not.
- **Release.** Anybody hands in the signatures of exactly a quorum of operators and of co-signers, over the digest of
  `crates/attestation`. The vault pays each id once, and no faster than its bucket refills (`burst`, `per_day`).
- **New guardians.** Both groups `propose` the next guardians, and these `accept` with their own signatures, so nobody
  takes over who cannot sign. The set number grows by one, and what was signed for the last set is worth nothing: a
  release that was not paid yet has to be signed again.
- **Recovery.** A third group, the recovery holders, can name new guardians when no sweep, proposal
  or acceptance has come in for `quiet` seconds. That counts only after `delay`, and a sweep or a proposal until then
  stops it. They can never move a coin. A release is no sign of the guardians: it never expires, so somebody may have
  held it back. It goes on working while a recovery is pending, and changes nothing about it.

No name is in two groups, each group is strictly ascending, and a quorum is more than half. A group has at most 32
names. `guardians`, `guardian_set`, `pending`, `active` and `settings` tell all of it. Signatures for anything but a
release are good for 7 days at most.

One unit is 10^11 fri. What is left of a deposit below one unit stays in the vault.

## What it trusts

- **The guardians.** 5 of 7 operators and 2 of 3 co-signers together can have the vault pay anything, at most `burst`
  at once and `per_day` a day. The vault does not check anything on Stellar.
- **The recovery holders**, but only once the guardians gave no sign for `quiet` and give none for `delay`.
- **The sequencers of Starknet.** A transaction counts as soon as it is `ACCEPTED_ON_L2`. Until Ethereum has the block
  (hours), the sequencers could still undo it, and a deposit that was already credited on Stellar would be gone. This
  is why the limits are small. `WANTED` in `crates/chains/src/starknet.rs` is the one place to change to
  `ACCEPTED_ON_L1`.
- **STRK**, an ERC-20 that its own governance can upgrade.

The signatures of a sweep or a proposal work more than once until they expire, so a proposal that was replaced can be
brought back, and guardians sign orders for about an hour. A vault that only pays for `quiet` seconds looks abandoned:
its guardians can show that they are there by proposing themselves.

## Costs

Measured on starknet-devnet 0.12.0, where one L2 gas costs 10^9 fri. The fee follows the price of the network.

| Call                                     | L2 gas        | Fee there  |
| ---------------------------------------- | ------------- | ---------- |
| first sweep of an address (deploys)      | 182 million   | 0.18 STRK  |
| later sweep of the same address          | 180 million   | 0.18 STRK  |
| refund, first at the address (deploys)   | 6 million     | 0.006 STRK |
| refund, later                            | 5 million     | 0.005 STRK |
| release, 5 + 2 signatures                | 181 million   | 0.18 STRK  |
| propose, 5 + 2 signatures, 12 names      | 193 million   | 0.19 STRK  |
| accept, 3 + 3 signatures                 | 161 million   | 0.16 STRK  |
| recover, 3 signatures, 12 names          | 101 million   | 0.10 STRK  |
| declaring the class of the vault, once   | 1,527 million | 1.5 STRK   |

On Starknet Sepolia one L2 gas cost 11.6 times as much on 31 December 2026: about 2.1 STRK for a sweep and as much for
a release. The smallest fee of a withdrawal is 0.5 STRK, so whoever runs the server pays the rest of a small one. The
fee covers the release from 2,100 STRK on.

Signatures are what is expensive, about 25 million L2 gas each, because secp256k1 is checked in Cairo.

A sweep records one event for every `maximum` at the address, in one transaction. Many hundred times `maximum` at one
address would not fit, and would stay there.

## Using it

`tools/deploy/src/vaults/starknet.ts` makes the vault. The account of the key has to have STRK before the first run:
it deploys itself. `artifacts/` holds the compiled classes that are declared. The Rust client knows the class hash of
`DepositAddress` and refuses a vault that uses another one, so both change together.

## Test

    ./test.sh

It checks the format, that `artifacts/` is what the sources build, runs the contract tests and then the Rust client
and the deploy tool against a devnet of its own. `universal-sierra-compiler` has to be 2.10 or newer.
