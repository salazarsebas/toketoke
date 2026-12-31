# Experiment log

Summaries, numbers and transaction links are in [TECHNICAL_FEASIBILITY.md](../research/TECHNICAL_FEASIBILITY.md). The prototypes behind them are not part of this repository, so most runs cannot be repeated by running our old scripts. Each row says what you can do instead. Versions used: soroban-sdk and Stellar CLI 30.1.0, Stellar protocol 30, Rust 1.100.1.

| Id | Experiment | Where it ran | How to repeat it |
| --- | --- | --- | --- |
| E01 | Deploy contracts | testnet | Deploy a contract with the Stellar CLI and read the fees |
| E02 | Replace the operator set | testnet | Read the linked transactions, or rotate a test registry of your own |
| E03, E04 | Register and issue an asset | testnet | Deploy an asset contract, hand its administrator role to a contract, set the issuer's key weight to 0 |
| E05 | Burn or lock | testnet | Build both calls and compare their fees |
| E06, E07, E09 | Authorization, quorum, replay | testnet | Sign with wrong, too few or old keys and submit |
| E08 | Double credit | testnet | Submit the same credit twice, and from two accounts at once |
| E10 | Concurrency | testnet | Send from one account and from many, with shared and separate storage keys |
| E11 | Failure shapes | testnet | Provoke each failure and record the raw RPC reply |
| E12 | Killed while sending | testnet | Kill a submitter between send and confirmation, restart, count the effects |
| E13 | Stop and resume | testnet | Stop a test contract and try every function |
| E14 | Supply against reserves | testnet, reserves simulated | Compare asset supply with a list you control |
| E15 | Costs | testnet, public network computed | Simulate the calls and price them with each network's settings |
| E23 | Expiring markers | testnet | Keep a marker in temporary storage and wait for it to expire |
| E27, E28, E29 | Supply, issuer lock, token form | testnet | Ordinary Stellar operations on a test asset |
| E30, E36, E39 | End to end, reorganization, theft | testnet and local regtest | Bitcoin Core in regtest; `invalidateblock` makes a reorganization |
| E31, E32 | Addresses on chain | testnet | Compare a contract's address with `bitcoin-cli deriveaddresses` |
| E33 | Light client cost | testnet, mainnet headers | Feed public headers to a light client contract |
| E34 | 64-byte transaction | simulated, cost on testnet | Unit test of a Merkle check with a 64-byte leaf |
| E37, E128 | Stuck payouts | local regtest | `testmempoolaccept` and `submitpackage` on two or three competing spends |
| E38 | Signet signature | testnet and signet | Mine a header on top of a signet block without signing it |
| E60 | Quorum cost | testnet | Simulate a check for each set size |
| E63 | Set size | simulated | A binomial model; state your own failure rates |
| E80 to E90 | Server choices | local | Benchmarks in containers; read factors, not digits |
| E124 | Retention | testnet | Ask a public RPC server for an old ledger |
