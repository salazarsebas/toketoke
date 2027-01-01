# Roadmap

No dates. An item is done when the code does it and somebody else can check it.

## The testnet release

Bitcoin signet and Stellar testnet came first, in both directions: contracts, guardians, server, website and TypeScript SDK. Ethereum, Solana, Starknet and an experiment with Thruput followed, and have their own lists below. [The README](README.md) says what of it works today.

## Missing for Bitcoin and in general

| Missing | Why it matters |
| --- | --- |
| A second, independent program for the co-signers | Today one bug affects both groups |
| Stopping credits while old deposits are not moved into the vault | Otherwise a depositor can take a credited deposit back if the signers are gone for weeks |
| Ending a payout whose deposit a very deep reorganization has erased | Its payees would wait for ever. The contract would need a proof that the deposit cannot come back |
| Contract upgrades and successors | A bug can only be fixed by a new deployment |
| A second light client on mainnet headers | Shows what real proof of work costs and protects |
| Exchange memos for bitcoin | Deposits of bitcoin to exchanges. The other three routes have them |
| A script for changing the keys of the operators' registry or of the Bitcoin vault | The contracts allow it, operators would do it by hand |

## The routes of Ethereum, Solana and Starknet

They run on the public test networks, with [addresses and the first transfers](deployments/README.md), and the website offers them.

| Missing | Why it matters |
| --- | --- |
| A way back after the sweep | Until the vault takes the coins, their depositor can take them back alone. Afterwards they depend on the guardians, or on the recovery holders who can name new ones |
| Finality on Ethereum for Starknet | A Starknet deposit counts hours before Ethereum has it |
| Stellar checking those chains | Today it believes signatures. A light client, or a proof, would replace that trust |
| Tokens other than the native coins | Only Ether, SOL and STRK move |
| Refunds in the lists of transfers | A deposit that its depositor took back says `refunded` on its own page, without the transaction, and is not in the list of an address |

## XLM on Thruput

| Missing | Why it matters |
| --- | --- |
| A way back that needs no guardians | Stellar could check a burn if Thruput had several independent validators and published their signatures |
| A second server of Futurenet for the guardians | There is one public one, and they believe it up to their limits |
| A way out of the escrow when Thruput is reset | XLM that was locked stays there |
| Transfers, webhooks and the SDK for this route | Locks and burns have paths of their own in the API |

## Before anybody talks about mainnet

All of these:

- an independent audit
- operators who are really independent of each other, on separate machines
- keys in hardware
- a review of the legal position
- evidence that somebody wants to use it

## Later, if these routes earn it

Routes that an issuer runs with its own operators and limits, and other networks where the same rules can be kept.
