# toketoke-chains

How the server and the guardian read and write Stellar, Bitcoin, Ethereum, Solana and Starknet. This crate carries data and nothing else. Rules about money are in the contracts, in the vaults and in [`toketoke-bitcoin`](../bitcoin).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/chains-parts-dark.svg">
  <img src="../../docs/diagrams/chains-parts.svg" alt="The modules of the crate: typed views of our contracts on Stellar, proofs and payouts for Bitcoin, one interface for the vaults on Ethereum, Solana and Starknet, and below them one client per network.">
</picture>

| Module | What it does |
| --- | --- |
| `stellar` | Speaks to an RPC server, sends a contract call so that it takes effect once, reads ledger entries and events |
| `bridge`, `gateway` | What our contracts store, as Rust types |
| `btc` | Reads Bitcoin from an Esplora server or a node, builds proofs, puts signatures into a payout and adds the child that pays for it |
| `vault` | What the vaults on other networks have in common. `Vault` reads. `Courier` also sends, from an account whose key it is given. The server gives one, a guardian only to bring a change of keys to a vault by hand. `refund` gives a wallet the call that takes back coins that were not swept |
| `ethereum`, `solana`, `starknet` | Those two interfaces over plain JSON-RPC, without the SDK of any network |
| `scval` | Arguments and results of contract calls |

## A call that takes effect once

A server may lose a transaction, answer too late or not at all, and our own process may stop in the middle. None of that may create tokens twice or forget a payment.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/chains-send-once-dark.svg">
  <img src="../../docs/diagrams/chains-send-once.svg" alt="Every pass looks at the ledger first. If the effect is there, it is done. If the transaction may still get in, the same one is sent again. Only if it never can is a new one built, and it is stored before it is sent.">
</picture>

- A transaction is stored before it is sent. Whoever starts again finds it and goes on with the same one.
- An answer to a send is never taken for a result. A transaction is over when it failed in a ledger, or when the ledger's own clock has passed its last second, 45 seconds after it was made.
- The contract's own record has the last word, whoever caused it.
- What waits offers ten times as much every 10 seconds, from 100 up to 100,000 stroops for each operation, because a node replaces a waiting transaction for nothing less.

The vaults follow the same order: look first, send the stored transaction again, make another one only when the first one can never run.

## When something counts

| Network | A deposit or payment counts when |
| --- | --- |
| Stellar | its ledger has closed |
| Bitcoin | it has the confirmations that contract and guardian ask for. This crate only says how many it has |
| Ethereum | its block is at or below the tag `finalized` |
| Solana | its slot is `finalized` |
| Starknet | it is `ACCEPTED_ON_L2`. Until Ethereum has the block, the sequencers could still undo it, and the limits of that vault are small because of this |

A server that answers "too many requests" is asked again up to four times, after the time it names or after waits that double. The addresses of servers never get into an error, because some providers put a key into them.

## Tests

```sh
cargo test -p toketoke-chains
```

compares against stored answers and vectors. The tests marked `ignored` need a network: `vaults/<network>/test.sh` starts a local one and runs those of its vault.

The crate belongs to this system and is not published. [`toketoke-bitcoin`](../bitcoin) and [`toketoke-attestation`](../attestation) are the two that stand alone.
