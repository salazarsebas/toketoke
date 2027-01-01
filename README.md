<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/wordmark-dark.svg">
    <img src="docs/images/wordmark.svg" alt="toketoke" width="360">
  </picture>
</p>

<p align="center"><b>Move native BTC, ETH, SOL and STRK into Stellar and back, and check every step yourself.</b></p>

<p align="center">
  <a href="https://github.com/salazarsebas/toketoke/actions/workflows/ci.yml"><img src="https://github.com/salazarsebas/toketoke/actions/workflows/ci.yml/badge.svg?branch=main" alt="Checks on main"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-0a7260" alt="License: Apache 2.0"></a>
  <a href="#what-works-today"><img src="https://img.shields.io/badge/networks-test%20only-8a4b00" alt="Test networks only"></a>
  <a href="SECURITY.md"><img src="https://img.shields.io/badge/independent%20audit-none%20yet-8a4b00" alt="No independent audit yet"></a>
</p>

<p align="center">
  <a href="https://toketoke.up.railway.app"><b>Open the test site</b></a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#what-you-have-to-trust">What you have to trust</a> ·
  <a href="#what-works-today">What works today</a> ·
  <a href="#try-it">Try it</a> ·
  <a href="#build-on-it">Build on it</a> ·
  <a href="#where-to-go-next">Documents</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/home-dark.webp">
  <img src="docs/images/home.webp" alt="The front page of the website: move native BTC, ETH, SOL and STRK into Stellar">
</picture>
<p align="center"><sub>The website with invented data. The real one, with test coins, is <a href="https://toketoke.up.railway.app">toketoke.up.railway.app</a>.</sub></p>

> [!IMPORTANT]
> toketoke runs on test networks only. The coins have no value, and nobody independent has audited the code.

## What it is

toketoke is a bridge between Stellar and four other networks. You send a coin from any wallet to an address made for your transfer, and its token arrives in your Stellar account. You give the token back, and the coin arrives at the address you name. You need no account with us, and for a deposit you connect no wallet on the other network.

Moving a coin to another chain means trusting somebody with it for a while. Few bridges say plainly who that is. This one says who could take the coins, how many, and what happens if they disappear, and then gives you the means to check it.

| Network | You send | You get on Stellar | Per transfer | Usual time | How Stellar knows about a deposit |
| --- | --- | --- | --- | --- | --- |
| Bitcoin signet | BTC | tkBTC | 0.00005 to 3 | 30 minutes | It checks the Bitcoin chain itself, and 5 of 7 operators confirm |
| Ethereum Sepolia | ETH | tkETH | 0.005 to 0.25 | 20 minutes | 5 of 7 operators and 2 of 3 co-signers sign |
| Solana devnet | SOL | tkSOL | 0.01 to 12.5 | 1 minute | 5 of 7 operators and 2 of 3 co-signers sign |
| Starknet Sepolia | STRK | tkSTRK | 25 to 25,000 | 1 minute | 5 of 7 operators and 2 of 3 co-signers sign |

Nearly all of that time is waiting until the other network can no longer undo the payment. The fee is 0.1 percent each way, with a minimum that follows what the transfer costs us. The tokens are ordinary Stellar assets with 7 decimals, so any Stellar wallet can hold them and any contract can use them.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/overview-dark.svg">
  <img src="docs/diagrams/overview.svg" alt="Coins are locked on Bitcoin, Ethereum, Solana and Starknet. Seven operators and three co-signers read and sign. Contracts on Stellar create the tokens. A server carries messages and holds no key to the reserve.">
</picture>

- **Vaults** hold the coins: a script on Bitcoin, a contract on Ethereum, Solana and Starknet. A vault pays only what both groups of guardians have signed.
- **Guardians** are ten programs in two groups, seven operators and three co-signers. Each reads the chains through servers of its own choice and signs only what it has seen there.
- **Contracts on Stellar** check the signatures, create a token once per deposit, and burn it before a coin leaves.
- **The server** runs the website and the API, and carries messages between the others. It holds no key to the reserve. While it is down, transfers wait.

### Into Stellar

1. You name your Stellar account, and an address of yours where the coins go back if something is wrong. The server answers with a deposit address, and your browser computes the same address again before it shows it.
2. You pay that address from any wallet.
3. The guardians read the payment from the chain and sign. Ether, SOL and STRK first move into the vault, which both groups sign too.
4. A contract on Stellar checks the signatures and creates the token in your account. The same deposit never counts twice.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/into-stellar-dark.svg">
  <img src="docs/diagrams/into-stellar.svg" alt="The steps of a deposit from Ethereum, Solana or Starknet, from asking for an address to the token in your account">
</picture>

### Out of Stellar

1. You sign one transaction in your Stellar wallet. It names the amount and the address that is to be paid.
2. The token is burned, and the withdrawal is written down on Stellar.
3. Both groups read that record and sign the payout.
4. Anybody can hand the signatures to the vault. It pays your address, once.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/out-of-stellar-dark.svg">
  <img src="docs/diagrams/out-of-stellar.svg" alt="The steps of a withdrawal to Ethereum, Solana or Starknet, from your signature to the coins at your address">
</picture>

Bitcoin works a little differently. A deposit needs a proof from the block headers besides the signatures. For a payout, Stellar first records the exact Bitcoin transaction, and that is the only one the guardians sign. Until it is recorded, you can cancel. The diagrams of Bitcoin are in [cross-chain flows](docs/architecture/CROSS_CHAIN_FLOWS.md).

### A deposit address that can do one thing

The address stands for your Stellar account, the token, your refund address and one transfer. Change any of them, and it is a different address. Whatever is paid there can move into the vault and become your token, or go back to your refund address, whoever sets it in motion.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/deposit-address-dark.svg">
  <img src="docs/diagrams/deposit-address.svg" alt="How a deposit address is computed from your account, and the two places where what is paid there can go">
</picture>

So you do not have to believe the address that a server shows you. The website and the SDK compute it from your own account and from contracts they were built for, and refuse to show another one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/address-dark.webp">
  <img src="docs/images/address.webp" alt="A deposit of ETH on the website: the address, its QR code, the result of the check, where the money is and what happens next">
</picture>

### XLM on Thruput, an experiment

[Project Thruput](https://www.thruput.network) is an experimental chain of the Stellar Development Foundation, with a public test network called Futurenet. toketoke takes test XLM there and back:

- **To Thruput, no guardian takes part.** XLM is locked in a contract on Stellar. A contract on Thruput checks the signatures of Stellar's own validators, 2 of the 3 it knows, and the path from there to your lock. Then it creates tkXLM. Anybody can bring the proof.
- **Back, the guardians sign,** 5 of 7 operators and 2 of 3 co-signers, because Stellar cannot check Thruput yet. They sign nothing while there are more tokens than locked XLM.

It took 4 minutes there and 16 seconds back on the public networks ([addresses and transactions](deployments/README.md#xlm-on-thruput)). Futurenet can be reset by its makers, and then tkXLM is gone. [More about it](thruput/README.md). toketoke is independent and not affiliated with the foundation.

## What you have to trust

toketoke is not trustless. Two groups of signers hold the reserve, and this is what they could do:

| | Bitcoin | Ethereum, Solana and Starknet |
| --- | --- | --- |
| Who confirms a deposit | A contract on Stellar, from Bitcoin's block headers, and 5 of 7 operators | 5 of 7 operators and 2 of 3 co-signers. Stellar cannot check these chains |
| Who can move the coins | 5 of 7 operators together with 2 of 3 co-signers | The same two groups |
| If both groups are compromised | They can steal the whole reserve | They can take what the vault lets through: 1 ETH, 50 SOL or 100,000 STRK at once, and ten times that in a day |
| If they disappear | You take back your own deposit after about a month if it was never credited. A third group can return the reserve after about six months | You take back a deposit that the vault has not taken, at any time. For the rest, a third group can name other guardians after about six months |
| Who can change the contracts | Nobody | Nobody |

**On the test networks one party runs all of these keys.** That shows that the software works and says nothing about decentralization.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/diagrams/who-can-do-what-dark.svg">
  <img src="docs/diagrams/who-can-do-what.svg" alt="A table of who can take coins, create unbacked tokens, stop transfers, change contracts, fees or guardians, and redirect coins">
</picture>

The [threat model](THREAT_MODEL.md) goes through the cases one by one, including those we do not protect against.

## What is different here

- **Any wallet can pay.** A deposit is a plain transfer to an address, on all four networks. There is nothing to connect and no approval to sign.
- **The browser checks the server.** If an address does not belong to your account, it is not shown.
- **No master key.** The contracts have no owner and cannot be upgraded. One guardian that sees something wrong can stop withdrawals for a day, and then cannot do it again for a week.
- **Limits in the contracts.** How much can be created on Stellar in a day is fixed there, and so is what leaves the vaults of Ethereum, Solana and Starknet. A Bitcoin script cannot limit what its signers take, which is why it needs more than signatures to create tkBTC.
- **You can count the reserve yourself.** [`count-reserve.ts`](examples/count-reserve.ts) asks a Bitcoin explorer and the contracts, and does not need our server to be honest.
- **A way back that needs nobody.** Your own key returns a deposit, without our servers or our guardians: bitcoin after about a month if it was never credited ([`take-back.ts`](examples/take-back.ts)), and ETH, SOL and STRK at any time until the vault takes them ([`take-back-vault.ts`](examples/take-back-vault.ts)).
- **Straight to an exchange.** ETH, SOL and STRK can go to an account that an exchange shares among its customers. The memo is part of the deposit address and of what the guardians sign.
- **Trouble is part of the design.** Every state of a transfer says where the money is, what happens next and what you can do. Nothing is called complete before it is.

## What works today

| Part | Bitcoin | Ethereum, Solana and Starknet |
| --- | --- | --- |
| Contracts | On Stellar testnet, with [addresses and explorer links](deployments/README.md) | A vault on Ethereum Sepolia, Solana devnet and Starknet Sepolia, the rest on Stellar testnet, with [addresses and explorer links](deployments/README.md) |
| Whole system, both directions | Tested with a Bitcoin chain of our own | Tested with a local node of each and Stellar testnet |
| With coins of the public test networks | [There and back](deployments/README.md#the-first-transfers) | [There and back](deployments/README.md#the-first-transfers) |
| Website, API and SDK | Deposit and withdrawal | Deposit and withdrawal |

Our server with the website and the API is at [toketoke.up.railway.app](https://toketoke.up.railway.app), and running your own takes one command. Only the native coins move: BTC, ETH, SOL and STRK, and XLM to Thruput. No other tokens do. The [roadmap](ROADMAP.md) lists what is missing.

## Try it

**With test coins, in the browser.** Open [toketoke.up.railway.app](https://toketoke.up.railway.app). You need a wallet with test coins of Bitcoin signet, Ethereum Sepolia, Solana devnet or Starknet Sepolia, and a Stellar account on testnet. The coins have no value.

**The website with invented data**, in two minutes. You need [bun](https://bun.sh). No money moves, real or test.

```sh
git clone https://github.com/salazarsebas/toketoke
cd toketoke
bun install
bun run --cwd apps/web mock      # open http://localhost:8788
```

**The whole system on your machine.** You need Docker with Compose and Buildx, and a connection to Stellar testnet.

```sh
infrastructure/up.sh             # a node of each network, new keys, new contracts
infrastructure/up.sh down lab    # stop, and keep keys and data
```

This starts the server, the database, ten guardians and a private node of Bitcoin, Ethereum, Solana and Starknet. The website is on `http://localhost:8080`. Make a deposit there, and pay the address it shows:

```sh
infrastructure/pay.sh ADDRESS AMOUNT
```

A withdrawal is signed in Varial, the Stellar wallet that used to be called Freighter, set to Test Net.

The [runbook](docs/operations/RUNBOOK.md) says more, and the [quickstart](docs/api/README.md) goes through a transfer on Bitcoin signet.

**The rules as tests.** With [rustup](https://rustup.rs), `cargo test --manifest-path contracts/Cargo.toml` runs what the contracts allow and refuse.

## Build on it

**TypeScript.** The [SDK](packages/sdk/README.md) runs in browsers, Node and bun. It computes every address itself and fails instead of returning one it could not check. It is not on npm yet, so use it from this repository.

```ts
import { chains, parseAmount, Toketoke } from "toketoke";
import deployment from "./testnet.json" with { type: "json" };

const toketoke = new Toketoke({
  baseUrl: "https://toketoke.up.railway.app", // or your own server
  rpc: "https://soroban-testnet.stellar.org",
  routes: deployment.routes, // from deployments/testnet.json, never from the API
});

const { id, instructions } = await toketoke.createTransfer({
  asset: "eth",
  source_chain: chains.ethereumSepolia,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount("0.01", 18),
  recipient: "G...",
  refund_address: "0x...", // yours on Ethereum, in case something goes wrong
});
if (instructions?.type === "send_to_vault") show(instructions.address); // computed here
const transfer = await toketoke.waitForTransfer(id);
```

**HTTP.** The [API](docs/api/README.md) has eleven paths, described in [OpenAPI](docs/api/openapi.yaml): assets, routes, quotes, transfers, transactions, reserves, status and Thruput. It needs no key.

**Rust.** Two of the [crates](crates/README.md) stand alone. [`toketoke-bitcoin`](crates/bitcoin/README.md) checks headers, proofs, scripts and payouts without allocation, so a Stellar contract can use it. [`toketoke-attestation`](crates/attestation/README.md) builds the messages the guardians sign.

## What is in this repository

| Folder | What it holds | Written in |
| --- | --- | --- |
| [`contracts`](contracts/README.md) | The contracts on Stellar: Bitcoin light client, guardian registry, bridge, gateway, issuer, and the escrow for Thruput | Rust, Soroban |
| [`vaults`](vaults) | The vaults on [Ethereum](vaults/ethereum/README.md), [Solana](vaults/solana/README.md) and [Starknet](vaults/starknet/README.md) | Solidity, Rust, Cairo |
| [`thruput`](thruput/README.md) | The route of XLM to Thruput: its two contracts there, the relay and the tests | Rust |
| [`crates`](crates/README.md) | Bitcoin rules, attestation messages, clients of the chains, and the guardian program | Rust |
| [`apps/server`](apps/server/README.md) | API, relay and worker in one small program, with PostgreSQL | Rust |
| [`apps/web`](apps/web/README.md) | The website | Astro, TypeScript |
| [`packages/sdk`](packages/sdk/README.md), [`examples`](examples) | The client for integrators, and small programs that use it | TypeScript |
| [`tools`](tools) | Deployment, a daily look at the rules of each network, and the program that draws the diagrams | TypeScript |
| [`tests`](tests/README.md) | The whole system with real programs, and attacks on it | TypeScript |
| [`infrastructure`](infrastructure) | The lab on one machine, images and hosting | Docker, shell |

## How it is checked

- Every change runs the tests of each part, a deposit and a withdrawal of each asset through the real programs, a search for secrets and known vulnerabilities, and the accessibility rules on every page.
- CI builds the Stellar contracts again and compares them with the [hashes](contracts/hashes.txt) in this repository. The deployed ones carry the same hashes, so you can tell that they come from this source.
- The [adversarial tests](tests/README.md) kill the server at every step, erase deposits with a reorganization, feed the guardians lies and steal the relayer's key. After each, the books have to agree with both chains.
- The code has had AI-assisted security reviews, and we followed up on each finding. That finds mistakes. It is not an audit.

Found something? [SECURITY.md](SECURITY.md) says how to report it in private.

## Where to go next

| | |
| --- | --- |
| [Vision](VISION.md) | What we are trying to do, and what we do not claim |
| [Architecture](ARCHITECTURE.md), [flows](docs/architecture/CROSS_CHAIN_FLOWS.md), [guardians](docs/architecture/GUARDIAN_NETWORK.md), [accounting](docs/architecture/ASSET_ACCOUNTING.md) | The parts and how they fit |
| [Threat model](THREAT_MODEL.md) | Who could do what, and what limits the damage |
| [Decisions](docs/decisions/README.md) | Why it is built this way |
| [API and quickstart](docs/api/README.md), [examples](examples) | For integrators |
| [Runbook](docs/operations/RUNBOOK.md), [deployment](docs/architecture/DEPLOYMENT.md), [monitoring](docs/operations/MONITORING.md) | For whoever runs it |
| [Feasibility](docs/research/TECHNICAL_FEASIBILITY.md), [experiments](docs/experiments/README.md), [other systems](docs/research/COMPETITIVE_ANALYSIS.md) | What we tried first, and how other bridges work and have failed |
| [Changelog](CHANGELOG.md), [roadmap](ROADMAP.md) | What is there and what is missing |

[CONTRIBUTING.md](CONTRIBUTING.md) says how to propose a change. Licensed under the [Apache License 2.0](LICENSE).

toketoke is independent software and is not affiliated with the Stellar Development Foundation or with any of the networks it connects.
