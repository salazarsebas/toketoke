# Decisions

One record per decision: the context, what was decided, what else was possible, what it costs and what would make us change it. The numbers come from the [experiments](../experiments/README.md). "Test networks" means Bitcoin signet and Stellar testnet. Records 0001 to 0012 are about the Bitcoin route.

| No. | Decision |
| --- | --- |
| [0001](0001-stellar-and-bitcoin-test-networks.md) | Stellar and Bitcoin first, on test networks only |
| [0002](0002-proof-and-attestation.md) | A proof on Stellar and an attestation by operators, both required |
| [0003](0003-signet-light-client.md) | A light client that checks signet's block signatures |
| [0004](0004-classic-asset.md) | A classic asset with a contract as administrator and a locked issuer |
| [0005](0005-fixed-speed-issuer.md) | Tokens are created by a contract without keys and with a fixed speed |
| [0006](0006-recorded-transaction.md) | The contract writes the exact Bitcoin transaction before anybody signs |
| [0007](0007-two-groups-and-recovery.md) | Two groups of signers and a late recovery group |
| [0008](0008-fee-paid-by-child.md) | The miner fee of a payout is paid by a child transaction |
| [0009](0009-no-upgrades-no-administrator.md) | No upgrades and no administrator in this release |
| [0010](0010-rust.md) | Rust for contracts, guardians and server |
| [0011](0011-postgresql-no-cache.md) | PostgreSQL and no cache |
| [0012](0012-one-small-server.md) | One small server |
| [0013](0013-vaults-that-believe-two-groups.md) | Vaults for Ethereum, Solana and Starknet, and Stellar believes both groups |
| [0014](0014-keys-that-change-and-a-way-back.md) | Vaults whose guardians can change, and coins that go back without them |
| [0015](0015-fees-that-follow-costs.md) | Smallest fees that follow costs, and memos for exchanges |
| [0016](0016-thruput-believes-stellars-validators.md) | Thruput checks Stellar's validators, and Stellar believes the guardians |
