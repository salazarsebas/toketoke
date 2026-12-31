# Roadmap

No dates. An item is done when the code does it and somebody else can check it.

## The testnet release

Bitcoin signet and Stellar testnet, both directions: contracts, guardians, server, website and TypeScript SDK. [The README](README.md) says what of it works today.

## Not in this release

| Missing | Why it matters |
| --- | --- |
| A second, independent program for the co-signers | Today one bug affects both groups |
| Stopping credits while old deposits are not moved into the vault | Otherwise a depositor can take a credited deposit back if the signers are gone for weeks |
| Ending a payout whose deposit a very deep reorganization has erased | Its payees would wait for ever. The contract would need a proof that the deposit cannot come back |
| Contract upgrades and successors | A bug can only be fixed by a new deployment |
| A second light client on mainnet headers | Shows what real proof of work costs and protects |
| Exchange memos (muxed Stellar recipients) | Deposits to exchanges |
| A script for changing signer or vault keys | The contracts allow it, operators would do it by hand |
| Webhooks | Integrators have to poll |

## The routes of Ethereum, Solana and Starknet

They run on the public test networks, with [addresses and the first transfers](deployments/README.md), and the website offers them.

| Missing | Why it matters |
| --- | --- |
| Fees that follow the price of gas | The smallest fee of a STRK withdrawal pays for a quarter of [what the payout costs](vaults/starknet/README.md#costs), and so would that of an Ether withdrawal to a new address with gas at 1 gwei. Fees are fixed when a gateway is made |
| Changing the guardian keys of a vault | A leaked or lost key stays one of its keys for good |
| A way back | A deposit that is never credited stays in the vault, and so does everything if the guardians are gone |
| Stellar checking those chains | Today it believes signatures. A light client, or a proof, would replace that trust |
| Tokens other than the native coins | Only Ether, SOL and STRK move |

## Before anybody talks about mainnet

All of these:

- an independent audit
- operators who are really independent of each other, on separate machines
- keys in hardware
- a review of the legal position
- evidence that somebody wants to use it

## Later, if the first route earns it

Routes that an issuer runs with its own operators and limits, and other networks where the same rules can be kept.
