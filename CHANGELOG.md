# Changelog

What changes for those who use toketoke or build on it, newest first. A change that needs new contracts says so, because it also brings new addresses. A crate or package that is published on its own keeps its own changelog next to its code.

## After the testnet release

### Added

- Ether, SOL and STRK as tkETH, tkSOL and tkSTRK, in both directions: a vault on each network and a gateway on Stellar, with new contracts and new addresses. Stellar cannot check these networks and believes 5 of 7 operators and 2 of 3 co-signers, see the [threat model](THREAT_MODEL.md). All three run on public test networks, Ethereum Sepolia, Solana devnet and Starknet Sepolia: [addresses and the first transfers](deployments/README.md).
- The website offers all four assets: deposits, withdrawals and a choice of network.
- The lab (`infrastructure/up.sh`) runs a node of Ethereum, Solana and Starknet too.
- TypeScript SDK: transfers of the three assets with `routes` pinned from the deployment file, a new instruction `send_to_vault`, and `vaultAddress`, `readGateway`, `gatewayWithdrawal` and `parseAddress`. It now has runtime dependencies, the hashes and curves of `@noble` and `@scure`.
- The crates [`toketoke-bitcoin`](crates/bitcoin) and [`toketoke-attestation`](crates/attestation) 0.1.0 are on crates.io ([bitcoin](https://crates.io/crates/toketoke-bitcoin), [attestation](https://crates.io/crates/toketoke-attestation)), and a workflow sends later versions without a stored key.

- Webhooks: give a public https address as `webhook_url` when you create a transfer, and the server sends one signed POST for each change of status. The answer shows `webhook_secret` once. The SDK checks the signature with `verifyWebhook`. See [`docs/api`](docs/api/README.md#webhooks).
- A daily look at the rules of every network that toketoke uses ([`tools/watch`](tools/watch)). It opens an issue when something changed or is announced.

- New vaults on Ethereum, Solana and Starknet, with new gateways, tokens and addresses ([decision 0014](docs/decisions/0014-keys-that-change-and-a-way-back.md)):
  - A depositor can take coins back at any time before the vault takes them, with their own key and without guardians or server. [`take-back-vault.ts`](examples/take-back-vault.ts) does it.
  - The guardians of a vault can be replaced. If they are gone for 182 days, recovery holders can name others.
- Deposits of Ether, SOL and STRK to an account that an exchange shares, with a memo or an address that starts with `M`.
- Smallest fees per direction that the council can change, announced a day before they rise ([decision 0015](docs/decisions/0015-fees-that-follow-costs.md)).

- XLM to Thruput and back: an escrow on Stellar, and on Futurenet a token and a contract that checks the signatures of Stellar's validators ([thruput](thruput/README.md), [decision 0016](docs/decisions/0016-thruput-believes-stellars-validators.md)). It runs on [the public test networks](deployments/README.md#xlm-on-thruput). The website has a page for it, and the API `/v1/thruput`, `/v1/thruput/locks/{id}` and `/v1/thruput/burns/{number}`.

- A public server with the website and the API at [toketoke.up.railway.app](https://toketoke.up.railway.app), on the test networks. One party runs it and all guardians.
- Before a burn on Thruput, the website shows the selector and the data of the call, to compare with what Thruput Wallet shows. Version 0.1.1 of that wallet calls it "Unknown call", because it does not read the older format in which our contract describes itself.

### Changed in the API

Described in [`docs/api/openapi.yaml`](docs/api/openapi.yaml). Read it before you update a client.

- `/v1/assets`, `/v1/routes`, `/v1/reserves` and `/v1/status` also list the assets and chains of the routes a server serves.
- `directions[]` in `/v1/status` has one deposit and one withdrawal per asset, and names it in `asset`. `available` and `maximum` are in that asset's decimals, 8 for bitcoin. A client that takes the first entry of a direction has to filter by asset.
- New values of `reason`: `chain_unread`, `fee_account_low` and `vault_refused`.
- A withdrawal to a recipient that cannot receive, such as a contract on Ethereum that rejects Ether or a program or sysvar on Solana, is refused with `recipient_cannot_receive` before any token is burned.
- A deposit on a route needs a `refund_address` on the source network, one that the depositor can sign with, and takes a `memo`. Its `derivation` has `type` `vault` with `salt`, `memo`, `refund`, `inner` and `commit`.
- `refund` of a transfer is the call with which the depositor takes the coins back, for as long as the vault has not taken them.
- The quote of a withdrawal on a route has `max_fee`, which is also an argument of the call to sign. `fee` in `/v1/routes` shows an announced change, and `/v1/status` the guardian set of each vault and a change that is pending.
- The smallest deposits are 0.005 ETH and 25 STRK. The old vaults are no longer served. Their coins can still be released by their guardians.
- A token on another chain has `kind` `token`. Transaction ids of those chains are written as their explorers write them.

### Changed

- Transfers settle sooner. Guardians look at all networks at once and at new work within seconds, and the server follows its Stellar transaction every second. In the lab, with a deposit and a withdrawal of all four assets at the same time, a transfer took 48 seconds on average before and 31 after. On public networks the wait until a payment is final is still nearly all of the time.
- The program of the Solana vault is built in the format SBPFv3, the only one that public clusters still take, so before it ran on local nodes only. Its source is the same, its bytes and its hash are new. To build it you need `cargo-build-sbf` 4.2 or newer.
- For those who run a guardian: the relay takes only attestations that end at midnight or noon UTC, as those of `toketoke-guardian` always did.
- The website names the wallet Varial, as Freighter is called since October 2026, uses its current library and says where to switch it to testnet.

### Fixed

- For those who run a server: a database stays with the gateways it began with, and the server does not start on one of others. New gateways count deposits from 0 again, and an old transaction could pass for a new one. Use an empty database after a new deployment. A lab made before needs `infrastructure/up.sh reset`, which deletes its keys and coins.
- The server uses more than one source of Bitcoin. With one alone, a payout that was signed waited for as long as that source was down.
- `available` for withdrawals of bitcoin, on the website and in `/v1/status` and `/v1/routes`, is no more than the reserve can pay. Before, it named only what the limit of the bridge left, 3 BTC, even with an empty reserve.
- `issued.height` in `/v1/reserves` is the ledger of Stellar for Ether, SOL and STRK too. It was the block of the other network, and the website called it a ledger.
- The page Transparency shows how much a vault lets through at once: 1 ETH, 50 SOL or 100,000 STRK. Before, it showed the largest single transfer under that name, which is less.
- A withdrawal of Ether to an address that nobody has used is now paid on Ethereum Sepolia. Since the last upgrade of that network a new account takes more gas than the server was ready to pay, so the withdrawal waited for ever. The account that pays for payouts should hold 0.03 ETH instead of 0.02.

## Testnet release, 31 December 2026

The first release: bitcoin from signet to Stellar testnet and back. Its addresses are in [`deployments/`](deployments/README.md).

### Added

- Contracts: a light client for signet, a registry of operators, a bridge that writes every Bitcoin transaction itself, and an issuer with a speed limit that nobody can raise.
- Guardians: one program for operators and co-signers. It checks everything against two sources on each chain before it signs.
- Server: public API without accounts, a relay for the guardians, and a worker that survives being killed at any step.
- Website: transfers in both directions, tracking, assets, reserve and supply, documentation for developers.
- TypeScript SDK without dependencies. It computes each deposit address again and does not believe the server.
- `infrastructure/up.sh` runs all of it on one machine, on signet or with a Bitcoin chain of its own.
- A way back without us: `examples/take-back.ts` returns a deposit that nobody moved for 4,320 blocks.
- A count without us: `examples/count-reserve.ts` compares the coins on Bitcoin with the tokens on Stellar, one coin at a time.

### Fixed before the release

- A deposit that a reorganization moved to another block is judged by its real age ([#11](https://github.com/salazarsebas/toketoke/pull/11)). This needed new contracts.

### Known limits

One party runs all guardians, nobody independent has audited the code, and no signet coins have gone through this deployment yet. The [threat model](THREAT_MODEL.md) and the [roadmap](ROADMAP.md) say what else is missing.
