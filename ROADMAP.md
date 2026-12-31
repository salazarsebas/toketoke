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

## Before anybody talks about mainnet

All of these:

- an independent audit
- operators who are really independent of each other, on separate machines
- keys in hardware
- a review of the legal position
- evidence that somebody wants to use it

## Later, if the first route earns it

Routes that an issuer runs with its own operators and limits, and other networks where the same rules can be kept.
