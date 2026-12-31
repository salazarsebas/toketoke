# Architecture

toketoke connects Bitcoin signet and Stellar testnet. You send signet bitcoin to an address and receive tkBTC, a token on Stellar. You give tkBTC back and receive signet bitcoin. Both are test coins without value.

This page is the way in. The details are in:

| Page | Question it answers |
| --- | --- |
| [Cross-chain flows](docs/architecture/CROSS_CHAIN_FLOWS.md) | What happens, state by state, and what if something fails? |
| [Asset accounting](docs/architecture/ASSET_ACCOUNTING.md) | How do reserve and tokens stay equal? |
| [Guardian network](docs/architecture/GUARDIAN_NETWORK.md) | Who signs, and what do they check first? |
| [Deployment](docs/architecture/DEPLOYMENT.md) | What runs where? |
| [Threat model](THREAT_MODEL.md) | What do you have to trust? |
| [Decisions](docs/decisions/README.md) | Why is it built this way? |

## The parts

```mermaid
flowchart LR
  subgraph B["Bitcoin signet"]
    D["deposit address"]
    V["vault address"]
  end
  subgraph S["Stellar testnet contracts"]
    C["bitcoin-client"]
    R["guardian-registry"]
    X["bridge"]
    I["issuer"]
    T["tkBTC"]
  end
  subgraph O["Off chain"]
    G["guardians: 7 operators, 3 co-signers"]
    W["server and website"]
  end
  D -- "inclusion proof" --> X
  X --> C
  X --> R
  X --> I --> T
  X -- "records the payout" --> V
  G -- "sign" --> X
  G -- "sign" --> V
  W -- "carries messages" --> X
```

| Part | What it does |
| --- | --- |
| `bitcoin-client` | A Stellar contract that follows signet block headers and their block signatures, and checks that a transaction is in a block. Nobody has special rights on it |
| `guardian-registry` | Holds the operators' keys and the quorum, and checks their signatures |
| `bridge` | Deposits, withdrawals, the list of the vault's coins, payouts, limits and stops. It stores what each deposit address stands for and what each payout pays, so a signer needs nothing from the server to check a record |
| `issuer` | The only administrator of the token. Creates it at a fixed speed. No keys, no roles |
| `tkBTC` | A classic Stellar asset with 7 decimals. Its issuing account is locked |
| Guardians | Operators confirm deposits and sign payouts. Co-signers sign payouts. They call out; nobody calls in. Each reads both chains from two sources |
| Server | One program with the API and a worker. It relays headers and signatures and serves the website. It holds no key that can move the reserve |

No contract can be upgraded and there is no administrator. A new version is a new deployment.

## Three rules

1. Bitcoin enters when a contract on Stellar has seen a proof of the payment **and** 5 of 7 operators have confirmed it.
2. Bitcoin leaves through a transaction that Stellar has recorded first, signed by 5 of 7 operators **and** 2 of 3 co-signers.
3. What is held and what was issued can be computed from both chains, without asking us.

## The repository

| Folder | Content |
| --- | --- |
| `contracts/` | The four Stellar contracts |
| [`crates/`](crates/README.md) | Rust libraries for Bitcoin proofs and scripts, attestations, chain access, and the guardian program |
| `apps/server/`, `apps/web/` | Server and website |
| `infrastructure/`, `tools/deploy/`, `tests/` | Running, deploying and testing the whole system |
| `packages/sdk/`, `examples/` | TypeScript SDK and examples |
| `deployments/` | Public addresses of the testnet deployment |
| `docs/` | Documentation, including the [API](docs/api/README.md) |
