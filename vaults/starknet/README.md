# Vault on Starknet

Holds the STRK behind tkSTRK. Cairo contracts, made once: no owner, no upgrade, no pause.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it, that the id was never paid and that enough may leave now.">
</picture>

## What it does

- **Deposit address.** Every commit has its own address, that of a `DepositAddress` contract which the vault would
  deploy with salt 0 and `[coin, commit high, commit low]`. Coins can be sent there before the contract exists.
- **Sweep.** Anybody calls `sweep(commit)`. The first time the vault deploys the contract, which sends all its STRK to
  the vault, later it calls `flush`, which only the vault may. The vault records what arrived as
  `Deposit { number, commit, units }`; the deposit id is the number. More than `maximum` becomes several deposits, and
  the last one is not left below `minimum`.
- **Release.** Anybody hands in the signatures of exactly a quorum of operators and of co-signers, over the digest of
  `crates/attestation`. The vault pays each id once, and no faster than its bucket refills (`burst`, `per_day`).

One unit is 10^11 fri. What is left of a deposit below one unit stays in the vault.

## What it trusts

- **The guardians.** 5 of 7 operators and 2 of 3 co-signers together can have the vault pay anything, at most `burst`
  at once and `per_day` a day. The vault does not check anything on Stellar.
- **The sequencers of Starknet.** A transaction counts as soon as it is `ACCEPTED_ON_L2`. Until Ethereum has the block
  (hours), the sequencers could still undo it, and a deposit that was already credited on Stellar would be gone. This
  is why the limits are small. `WANTED` in `crates/chains/src/starknet.rs` is the one place to change to
  `ACCEPTED_ON_L1`.
- **STRK**, an ERC-20 that its own governance can upgrade.

## Costs

Measured on starknet-devnet 0.12.0, where one L2 gas costs 10^9 fri. The fee follows the price of the network.

| Call                                  | L2 gas      | Fee there  |
| ------------------------------------- | ----------- | ---------- |
| first sweep of an address (deploys)   | 5 million   | 0.005 STRK |
| later sweep of the same address       | 3 million   | 0.003 STRK |
| release, 5 + 2 signatures             | 181 million | 0.18 STRK  |

On Starknet Sepolia one L2 gas cost 11.6 times as much on 31 December 2026: 0.06 STRK for the first sweep of an address
and 2.1 STRK for a release. The smallest fee of a withdrawal is 0.5 STRK, so whoever runs the server pays the rest of a
small one. The fee covers the release from 2,100 STRK on.

A release is expensive because secp256k1 is checked in Cairo.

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
