# toketoke

A bridge between Bitcoin signet and Stellar testnet. You send signet bitcoin to an address and receive tkBTC, a token on Stellar. You give tkBTC back and receive signet bitcoin. Every step can be checked on the two chains.

**Test networks only. The coins have no value. Nobody independent has audited the code.**

![A deposit from Bitcoin to Stellar on the website](docs/images/transfer.webp)

## What works today

| Part | State |
| --- | --- |
| [Contracts](contracts/README.md): signet light client, operator registry, bridge, token issuer | On Stellar testnet, [addresses and explorer links](deployments/README.md). The code on chain has the [hashes](contracts/hashes.txt) that CI gets when it builds the source again |
| [Guardian](crates/guardian/README.md): the program of operators and co-signers | Works in both directions |
| [Server](apps/server/README.md): API, relay, worker | Works in both directions. There is no public address yet, you run your own |
| [Website](apps/web/README.md) and [TypeScript SDK](packages/sdk/README.md) | Deposit and withdrawal, for signet or a regtest chain of your own |
| Whole system on one machine | `infrastructure/up.sh`: deposits and withdrawals from the website, with a private Bitcoin and contracts of your own on Stellar testnet |
| Signet | The light client follows the chain. Nobody has moved signet coins through this deployment yet |

There are no webhooks, no user accounts and no upgrade key.

## Try it in five minutes

You need [bun](https://bun.sh). This shows the website with invented data. No money, real or test, moves.

```sh
git clone https://github.com/salazarsebas/toketoke
cd toketoke
bun install
bun run --cwd apps/web mock      # open http://localhost:8788
```

The deposit example and the address check run against the same kind of stand-in:

```sh
cd examples && bun run test
```

With [rustup](https://rustup.rs), the rules of the bridge run as tests (the first build takes longer):

```sh
cargo test --manifest-path contracts/Cargo.toml
```

## Run the whole system

With Docker, Compose and Buildx, and a connection to Stellar testnet:

```sh
infrastructure/up.sh            # own Bitcoin node, new keys, new contracts on testnet
infrastructure/up.sh down lab   # stop, keep keys and data
```

It starts the server, the database and all ten guardians; the website is on `http://localhost:8080`. The first start takes about ten minutes. The site shows the commands that pay a deposit and mine blocks, so a transfer takes about two minutes. More in the [runbook](docs/operations/RUNBOOK.md). The end-to-end tests are in [`tests/e2e`](tests/e2e), and [`ci/e2e.sh`](ci/e2e.sh) runs them.

To make a transfer on signet against a running server, see the [quickstart](docs/api/README.md).

## How it works

```mermaid
sequenceDiagram
  participant U as You
  participant B as Bitcoin signet
  participant G as Guardians
  participant S as Stellar testnet
  U->>B: pay your deposit address
  G->>S: attest the deposit
  S->>S: check proof and 5 of 7 signatures, create tkBTC
  S->>U: tkBTC
  U->>S: request a withdrawal
  S->>S: burn and record the exact Bitcoin transaction
  G->>B: sign it, 5 of 7 and 2 of 3
  B->>U: bitcoin
  S->>S: check the proof of the payout
```

## What you have to trust

Five of seven operators and two of three co-signers release the reserve together. If both groups are compromised, it can be stolen. If they disappear, a third group can return it after about six months. No single key can close the way out. On this test network, one party runs all of them, so it shows that the software works and says nothing about decentralization. Nobody independent has audited the code.

The [threat model](THREAT_MODEL.md) goes through the cases one by one.

## Where to go next

| | |
| --- | --- |
| [Vision](VISION.md) | What we are trying to do |
| [Architecture](ARCHITECTURE.md) | The parts and how they fit |
| [API and quickstart](docs/api/README.md), [examples](examples) | For integrators |
| [Decisions](docs/decisions/README.md) | Why it is built this way |
| [Feasibility](docs/research/TECHNICAL_FEASIBILITY.md), [experiments](docs/experiments/README.md) | What we tested first, and what broke |
| [Other systems](docs/research/COMPETITIVE_ANALYSIS.md) | How bridges work and how they have failed |
| [Changelog](CHANGELOG.md), [roadmap](ROADMAP.md) | What is there and what is missing |

[CONTRIBUTING.md](CONTRIBUTING.md) says how to propose a change, [SECURITY.md](SECURITY.md) how to report a vulnerability in private. Licensed under the [Apache License 2.0](LICENSE).
