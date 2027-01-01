# Architecture

toketoke connects test networks with Stellar testnet. You send signet bitcoin to an address and receive tkBTC, a token on Stellar. You give tkBTC back and receive signet bitcoin. Ether, SOL and STRK work the same way as tkETH, tkSOL and tkSTRK. All of them are test coins without value.

Bitcoin and the other three are not alike underneath. For Bitcoin a contract on Stellar checks the other chain itself. For Ethereum, Solana and Starknet it cannot: it believes 5 of 7 operators and 2 of 3 co-signers.

**Where the routes run.** On public test networks: Bitcoin signet, Ethereum Sepolia, Solana devnet and Starknet Sepolia, with the contracts on Stellar testnet. The [addresses and the first transfers](deployments/README.md) are listed. The whole-system test moves all three newer coins in both directions, with local nodes of Ethereum, Solana and Starknet. The website, the API and the TypeScript SDK offer all four assets, and the lab (`infrastructure/up.sh`) runs a node of each network. Apart from them, an experiment takes test XLM to Thruput's Futurenet and back. The website and the API offer it, the SDK does not yet.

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

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/overview-dark.svg">
  <img src="docs/diagrams/overview.svg" alt="The whole system. Coins are locked on four test networks: at a vault address on Bitcoin signet and in one vault each on Ethereum, Solana and Starknet. 7 operators, of whom 5 sign, and 3 co-signers, of whom 2 sign, sign for every network. On Stellar testnet the bridge (Bitcoin, with bitcoin-client) and three gateways check signatures with guardian-registry and have an issuer each create tkBTC, tkETH, tkSOL and tkSTRK. The server carries messages and holds no reserve key.">
</picture>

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

## The parts for Ethereum, Solana and Starknet

| Part | What it does |
| --- | --- |
| Vault, one per network | Holds the coins: [a contract on Ethereum](vaults/ethereum/README.md), [a program on Solana](vaults/solana/README.md), [a contract on Starknet](vaults/starknet/README.md). No owner, no upgrade, no pause. Its limits are fixed when it is made. Its two groups can name the next ones, and recovery holders can do it if they are gone ([decision](docs/decisions/0014-keys-that-change-and-a-way-back.md)) |
| `gateway`, one per vault | A Stellar contract. `credit` creates tokens for a deposit that both groups attest. `withdraw` burns them and records what the vault has to pay |
| `issuer`, one per token | The same contract as for tkBTC, with the gateway as its bridge |
| `guardian-registry`, two | The operators' registry is the one the bridge uses. A second one holds the co-signers' keys, so that every gateway can ask for two quorums |
| Message keys | Each operator and co-signer has a secp256k1 key that signs what a vault does: sweeps, releases and changes of its groups |
| `crates/chains` | What server and guardians know of a vault: deposits, releases and whether something is final |

**The deposit address needs no wallet.** It follows from the vault and 32 bytes that stand for the Stellar network, the gateway, your account with a memo if there is one, a refund address and a number. The SDK computes it again from your own account and compares. Any wallet or exchange of that network can pay it. Coins sent there can only move into the vault, under those 32 bytes, or back to the refund address.

**Anybody can bring what the guardians signed.** With the signatures of both groups, `sweep` moves what waits at a deposit address into the vault and records a deposit, and `release` pays a withdrawal. Our server makes both calls and pays for them. `refund` needs no guardian: the holder of the refund address takes everything back that was not swept yet.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/into-stellar-dark.svg">
  <img src="docs/diagrams/into-stellar.svg" alt="Sequence into Stellar. You ask for a deposit address and compute it again. You pay it from any wallet. The guardians check it and sign the sweep, the server, or anybody, brings it, and the vault records a deposit. Guardians read it when it is final, and 5 of 7 operators and 2 of 3 co-signers sign. The gateway checks both groups, and the issuer creates the tokens once.">
</picture>

Both directions, step by step, are in [cross-chain flows](docs/architecture/CROSS_CHAIN_FLOWS.md).

## The parts for XLM on Thruput

| Part | What it does |
| --- | --- |
| `escrow` | A Stellar contract that holds the locked XLM. It pays a burn that 5 of 7 operators and 2 of 3 co-signers attest, within its limits |
| `client`, on Thruput's Futurenet | Checks the signatures of Stellar's validators, 2 of the 3 it knows, on a ledger. No guardian takes part |
| `bridge`, on Thruput's Futurenet | The tkXLM token. Creates it for a lock that the client can prove, and burns it for a payment on Stellar |
| Relay | Brings the proof of a lock to Thruput. Anybody can do it instead |

The [page of the route](thruput/README.md) explains it, and [decision 0016](docs/decisions/0016-thruput-believes-stellars-validators.md) says why it is built this way.

## Three rules

For Bitcoin:

1. Bitcoin enters when a contract on Stellar has seen a proof of the payment **and** 5 of 7 operators have confirmed it.
2. Bitcoin leaves through a transaction that Stellar has recorded first, signed by 5 of 7 operators **and** 2 of 3 co-signers.
3. What is held and what was issued can be computed from both chains, without asking us.

For Ethereum, Solana and Starknet:

1. Tokens are created when 5 of 7 operators **and** 2 of 3 co-signers attest a deposit, once per deposit.
2. A vault pays when 5 of 7 operators **and** 2 of 3 co-signers sign, once per withdrawal, and no faster than its limit.
3. What a vault holds and what was issued can be read from both chains.

For XLM on Thruput:

1. tkXLM is created when the signatures of Stellar's validators prove a lock, once per lock.
2. XLM leaves the escrow when 5 of 7 operators **and** 2 of 3 co-signers attest a burn, once per burn.
3. What is locked and what was created can be read from both chains.

## The repository

| Folder | Content |
| --- | --- |
| `contracts/` | The six Stellar contracts |
| `vaults/` | The vaults on Ethereum, Solana and Starknet |
| [`thruput/`](thruput/README.md) | The route of XLM to Thruput: two contracts there, the relay and the tests |
| [`crates/`](crates/README.md) | Rust libraries for Bitcoin proofs and scripts, attestations, chain access, and the guardian program |
| `apps/server/`, `apps/web/` | Server and website |
| `infrastructure/`, `tools/deploy/`, `tests/` | Running, deploying and testing the whole system |
| `tools/watch/`, `tools/diagrams/` | A daily look at the rules of each network, and the program that draws the diagrams |
| `packages/sdk/`, `examples/` | TypeScript SDK and examples |
| `deployments/` | Public addresses of the testnet deployment |
| `docs/` | Documentation, including the [API](docs/api/README.md) |
