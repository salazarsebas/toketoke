# Vault on Ethereum

`src/Vault.sol` holds the Ether that is tkETH on Stellar. It has no owner, no upgrade and no pause. Only its guardians
can change, and only as described below. Amounts are units of the token, which has 7 decimals: 1 unit is 10^11 wei.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it and its current groups, that the id was never paid and that enough may leave now.">
</picture>

## What it does

- **Deposit address.** CREATE2 from the vault with the commit as salt and the 22 bytes `PUSH20 <vault> SELFDESTRUCT` as
  init code. Coins can wait there before anything exists at the address. The commit is the keccak256 of an inner commit
  and of the address that gets a refund. `sweep`, signed by both groups of guardians, makes the contract, which hands
  its balance to the vault and is gone, so the address works again in a later transaction (EIP-6780). Below
  the minimum nothing moves. Above the maximum the amount becomes several deposits of about the same size. What is below
  one unit stays in the vault without a record.
- **Refund.** Until a sweep, the coins are still their owner's: `refund(inner, refund)` gives everything at the deposit
  address to `refund`, who has to be the caller, at any time and below the minimum too. It is safe because only coins
  inside the vault are ever credited on Stellar.
- **Release.** `release` pays a withdrawal that a quorum of operators and a quorum of co-signers signed, once per id,
  out of a bucket that holds at most `burst` and refills `per_day` a day.
- **New guardians.** Both groups `propose` the next guardians, and these `accept` with their own signatures, so nobody
  takes over who cannot sign. The set number grows by one, and what was signed for the last set is worth nothing: a
  release that was not paid yet has to be signed again.
- **Recovery.** A third group, the recovery holders, can name new guardians when no sweep, proposal
  or acceptance has come in for `quiet` seconds. That counts only after `delay`, and a sweep or a proposal until then
  stops it. They can never move a coin. A release is no sign of the guardians: it never expires, so somebody may have
  held it back. It goes on working while a recovery is pending, and changes nothing about it.

The guardians are encoded as three quorums and three sizes, one byte each, and then 20 bytes per name: operators,
co-signers, recovery holders. No name is in two groups, each group is strictly ascending, and a quorum is more than
half. A group has at most 255 names. `groups()`, `guardianSet()`, `pending()`, `active()`, `quiet()` and `delay()` tell
all of it. The vault keeps the encoded list as the code of a small contract, because a slot of storage for each name
would cost more.

Signatures for anything but a release are good for 7 days at most.

## What it trusts

The guardians: 5 of 7 operators together with 2 of 3 co-signers can have it pay anybody, at most `burst` at once and
`per_day` a day after that. For money going into Stellar, the contracts there believe the same two groups. Nothing is
checked by a light client.

If a quorum of the recovery holders is dishonest, it can take over a vault whose guardians gave no sign for `quiet`
and give none for `delay`.

Limits to know:

- Until they expire, the signatures of a sweep or a proposal work more than once. A proposal that was replaced can be
  brought back that way, so guardians sign orders for about an hour. It still takes the new
  guardians' own signatures to put it in force.
- A vault that only pays for `quiet` seconds looks abandoned. Its guardians can show that they are there by proposing
  themselves.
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
| the vault itself                                    | 2,119,276          | 14,563,928 |
| payment to a deposit address, by whoever sends it   | 21,000             | 204,600    |
| first sweep of a vault, 5 + 2 signatures            | 140,725            | 210,545    |
| later sweep                                         | 123,625            | 112,625    |
| refund                                              | 68,555             | 44,855     |
| release, 5 + 2 signatures                           | 113,422            | 205,942    |
| release to an address that nobody has used          | 138,422            | 389,542    |
| propose, 5 + 2 signatures, 12 names                 | 201,858            | 783,836    |
| accept, 3 + 3 signatures                            | 74,934             | 77,118     |
| recover, 3 signatures, 12 names                     | 174,578            | 749,356    |

`gas.sh` measures them on an anvil of its own, with the rules of either (`amsterdam` and `prague`), not on Sepolia. The
server pays for at most 600,000 gas in a release, and the dearest one leaves 210,000 of it to a recipient that runs
code.

Making the vault is far from the limits of Sepolia, as read there on 31 December 2026. A node of it estimates 14,805,368
gas for making it through the proxy. A block has room for 200,000,000, and the largest transaction in 400 blocks took
149,833,544, with a limit of 158,595,059. The 16,777,216 of [EIP-7825](https://eips.ethereum.org/EIPS/eip-7825), which
the vault is at 88 % of, no longer bounds the whole: 740 of 61,474 transactions had a higher limit. Since the upgrade it
only counts execution and not new state, which is most of what a vault costs.

## How to test

Needs Foundry 1.11 or newer, `jq`, Python 3 and Rust.

```sh
vaults/ethereum/test.sh           # format, artifact.json, forge test, gas.sh, and the client against its own anvil
vaults/ethereum/test.sh --check   # only that artifact.json is what the source builds
vaults/ethereum/test.sh --update  # write artifact.json again after a change to the contract
```

`artifact.json` is what `tools/deploy` deploys, through the proxy at `0x4e59b44847b379578588920cA78FbF26c0B4956C`, so
the same settings give the same address on every chain. `bun test` in `tools/deploy` checks that on an anvil.
