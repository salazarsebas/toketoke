# Vault on Ethereum

`src/Vault.sol` holds the Ether that is tkETH on Stellar. It has no owner, no upgrade and no pause. Amounts are units
of the token, which has 7 decimals: 1 unit is 10^11 wei.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it, that the id was never paid and that enough may leave now.">
</picture>

## What it does

- **Deposit address.** CREATE2 from the vault with the commit as salt and the 22 bytes `PUSH20 <vault> SELFDESTRUCT` as
  init code. Coins can wait there before anything exists at the address. `sweep(commit)`, open to anybody, makes the
  contract, which hands its balance to the vault and is gone, so the address works again in a later transaction
  (EIP-6780). Below the minimum nothing moves. Above the maximum the amount becomes several deposits of about the same
  size. What is below one unit stays in the vault without a record.
- **Release.** `release` pays a withdrawal that a quorum of operators and a quorum of co-signers signed, once per id,
  out of a bucket that holds at most `burst` and refills `per_day` a day. The caller passes the lists of guardians,
  which have to hash to what the vault was made with.

## What it trusts

The guardians: 5 of 7 operators together with 2 of 3 co-signers can have it pay anybody, at most `burst` at once and
`per_day` a day after that. For money going into Stellar, the contracts there believe the same two groups. Nothing is
checked by a light client.

Limits to know:

- A sweep writes one event per deposit. An amount of thousands of times `maximum` at one address would take more gas
  than a block has, and could not be swept.
- A recipient that refuses Ether, or needs more than about 200,000 gas to take it, cannot be paid. Our API asks the
  chain and refuses such an address before anything is burned. Somebody who calls the gateway without it can still
  name one, and then the tokens are gone. The signatures stay valid, so it can be paid once it accepts.
- Deposit addresses rely on `SELFDESTRUCT` in the transaction that creates the contract. The opcode is deprecated
  (EIP-6049). If an upgrade of Ethereum took it away, coins could no longer be moved from a deposit address, so another
  vault would have to be in use before that.

## The client

`crates/chains/src/ethereum` speaks JSON-RPC. Final is the block tag `finalized`, about a quarter of an hour on
Sepolia. A transaction of ours whose fee limit is below what blocks ask for is not dead by itself, so `send` then
spends its nonce on a transfer of nothing to our own account, with a higher fee. Once that is final, the first
transaction reports `Dead` and is prepared again.

## Gas

Sepolia has the rules of the Glamsterdam upgrade, where every byte of new state is charged
([EIP-8037](https://eips.ethereum.org/EIPS/eip-8037)). Mainnet will follow. Measured on 31 December 2026:

| Call                                                | Before the upgrade | On Sepolia |
| --------------------------------------------------- | ------------------ | ---------- |
| payment to a deposit address, by whoever sends it   | 21,000             | 204,600    |
| first sweep of a vault                              | 83,841             | 145,861    |
| later sweep                                         | 66,741             | 47,929     |
| release, 5 + 2 signatures                           | 118,444            | 208,044    |
| release to an address that nobody has used          | 146,000, estimated | 394,520            |

The server pays for at most 600,000 gas in a release. Anvil 1.11 knows these rules, and the client's test runs with them.

## How to test

Needs Foundry 1.11 or newer, `jq` and Rust.

```sh
vaults/ethereum/test.sh           # format, artifact.json, forge test, and the client against its own anvil
vaults/ethereum/test.sh --check   # only that artifact.json is what the source builds
vaults/ethereum/test.sh --update  # write artifact.json again after a change to the contract
```

`artifact.json` is what `tools/deploy` deploys, through the proxy at `0x4e59b44847b379578588920cA78FbF26c0B4956C`, so
the same settings give the same address on every chain. `bun test` in `tools/deploy` checks that on an anvil.
