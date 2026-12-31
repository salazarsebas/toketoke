# Changelog

What changes for those who use toketoke or build on it, newest first. A change that needs new contracts says so, because it also brings new addresses. A crate or package that is published on its own keeps its own changelog next to its code.

## After the testnet release

### Changed

- The website names the wallet Varial, as Freighter is called since October 2026, uses its current library and says where to switch it to testnet.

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
