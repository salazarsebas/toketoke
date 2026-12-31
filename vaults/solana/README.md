# The vault on Solana

A native program (`pinocchio`, no Anchor) that holds SOL for toketoke. Many vaults live in one program, each at the
address that its settings give, and nobody owns any of them. The client is `crates/chains/src/solana.rs`, the
deployment `tools/deploy/src/vaults/solana.ts`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it, that the id was never paid and that enough may leave now.">
</picture>

## Instructions

The first byte of the data says which one. All numbers are little-endian.

- `0 Create { settings }`: anybody may call it. Other settings give another address, so nobody can take the place of a
  vault with other keys. Accounts: payer, vault, system.
- `1 Sweep { commit: [u8; 32], number: u32 }`: moves what is at the deposit address into the vault and records it.
  Numbers of a commit start at 0 and have no gaps: the server looks for the next one only, so a deposit that somebody
  swept under any other would be lost to it. Accounts: payer, vault, deposit, record, system, and after the first one
  the record before.
- `2 Release { id, recipient, units: u64, operators: u16, cosigners: u16, signatures }`: the two bitmaps, then 65 bytes
  for each set bit, operators first. Accounts: payer, vault, recipient, paid mark, system.

The settings, as stored and hashed: genesis hash, Stellar network id, gateway id (32 bytes each), minimum, maximum,
burst, per day (u64), the two quorums, the two counts (one byte each), the names of the operators and of the
co-signers (20 bytes each, ascending). Beside the common rules of every vault: `maximum >= 2 * minimum`, `minimum` is
at least the rent of an empty account (8 909 units where that is 890 880 lamports), groups of at most 16 and at most 12 signatures, because a
release has to fit into one transaction.

A sweep takes all of up to `maximum`, also what is below one unit. Of more it takes `min(maximum, units - minimum)`,
so that what stays is always a deposit of its own.

## Accounts

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/solana-accounts-dark.svg">
  <img src="../../docs/diagrams/solana-accounts.svg" alt="Sweep moves coins from a deposit address into the vault and writes a record. Release pays the recipient from the vault and leaves a paid mark for the id of the withdrawal.">
</picture>

| Account | Seeds | Data |
| --- | --- | --- |
| vault | `"vault"`, sha256(settings) | tag 1, bucket, its time, settings |
| deposit address | `"deposit"`, vault, commit | none, an ordinary system account |
| record (its address is the deposit id) | `"record"`, vault, commit, number | tag 2, vault, commit, units |
| paid mark | `"paid"`, vault, id | none |

The vault account holds the coins. Its own rent never leaves it and does not count as held. Accounts are made by top
up, allocate and assign, so that coins sent to an address in advance block nothing.

## What it trusts

5 of 7 operators and 2 of 3 co-signers (or whatever the settings say) for what leaves, at most `burst` at once and
`per_day` a day after that. Nothing else: no owner, no pause. It cannot read the genesis hash, so it believes the one
in its settings. Time is the cluster's estimate.

A payment to an account that does not exist yet has to be at least the rent of an empty account, or the cluster
refuses it: the gateway's `minimum` must not be lower than the vault's.

## On a cluster

The program's address is in `program-id.txt`. Its keypair is not in the repository: it is in
`~/.config/toketoke/solana/program.json`, mode 600, and is needed to put the program on a cluster:

```sh
solana program deploy --final --url <cluster> \
  --program-id ~/.config/toketoke/solana/program.json vault.so
```

Clusters take new programs only in the format SBPFv3, since
[SIMD-0500](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0500-disable-deployment-of-sbpf-v0-v1-v2.md),
so `test.sh` builds with `--arch v3`. That takes `cargo-build-sbf` 4.2 and `solana` 4.0 or newer. Older ones know a
draft of the format and refuse the file.

Use a program address on one cluster only, and make a new keypair for the next one. A vault's address depends on the
program and its settings, and what guardians sign names the vault: the same vault on a second cluster would accept the
signatures of the first.

`--final` leaves no upgrade authority. **An upgradeable vault is no vault**: whoever may change the program may take
everything. The deploy tool refuses a program that can still be changed.

## Cost

Compute units as the program's tests measured them (each try for an address adds 1 500, so they differ a little), rent
and fees on a local validator. The caller pays the rent and it stays in the accounts.

| Call | Compute units | Rent in lamports | Fee in lamports |
| --- | --- | --- | --- |
| sweep | 13 264 | 1 398 960 (record) | 5 000 and 600 for priority |
| release, 5 + 2 signatures | 187 354 | 890 880 (paid mark) | 5 000 and 4 000 for priority |

On devnet a byte cost 2 575 lamports instead of 6 960 on 31 December 2026: 517 575 for the record, 329 600 for the paid
mark, and 0.093 SOL for the program itself.

## Testing

`./test.sh` does everything: format, lints, a fresh build, the program's tests against it, and the client against a
`solana-test-validator` that the test starts and stops. There it also deploys the program as above, because a program
that a validator starts with is not held to the rules for new ones.

**`vault.so` is what this source gives on Linux x86-64**, and there the test compares every byte. Solana's tools bring
a compiled standard library that differs a little between systems, so a Mac makes a program that does the same and
is not identical. After a change of the source, take `vault.so` from the failed job of the pull request and write its
SHA-256 into `vault.so.sha256`.
