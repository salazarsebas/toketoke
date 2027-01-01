# The vault on Solana

A native program (`pinocchio`, no Anchor) that holds SOL for toketoke. Many vaults live in one program, each at the
address that its settings give, and nobody owns any of them. The client is `crates/chains/src/solana.rs`, the
deployment `tools/deploy/src/vaults/solana.ts`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/vault-release-dark.svg">
  <img src="../../docs/diagrams/vault-release.svg" alt="Before a vault pays it checks that 5 of 7 operators and 2 of 3 co-signers signed, that the message is meant for it and its current groups, that the id was never paid and that enough may leave now.">
</picture>

## Instructions

The first byte of the data says which one. All numbers are little-endian.

- `0 Create { settings }`: anybody may call it. Other settings give another address, so nobody can take the place of a
  vault with other keys. Accounts: payer, vault, system.
- `1 Sweep { commit: [u8; 32], number: u32, expiry: u64, operators: u16, cosigners: u16, signatures }`: moves what is at
  the deposit address into the vault and records it. Both groups sign, so coins only enter when the guardians are there
  to credit them. Numbers of a commit start at 0 and have no gaps: the server looks for the next one only, so a deposit
  that somebody swept under any other would be lost to it. The number is not signed: until it expires, an order is good
  for every deposit to its address. Accounts: payer, vault, deposit, record, system, and after the first one the record
  before.
- `2 Release { id, recipient, units: u64, operators: u16, cosigners: u16, signatures }`. Accounts: payer, vault,
  recipient, paid mark, system.
- `3 Refund { inner: [u8; 32] }`: everything at the deposit address of `keccak256(inner || caller)` goes to the caller,
  who signs. At any time, whatever the amount, also before the vault exists. It reads and changes nothing of the vault.
  Accounts: caller (writable), vault (read only), deposit, system. Another account may pay the fee.
- `4 Propose { expiry: u64, operators: u16, cosigners: u16, groups, signatures }`: makes new groups pending, in the place
  of any others. Accounts: vault.
- `5 Accept { expiry: u64, operators: u16, cosigners: u16, signatures }`: the pending groups sign and become the
  current ones. Accounts: vault.
- `6 Recover { expiry: u64, holders: u16, groups, signatures }`: the recovery holders make new groups pending, after
  `quiet` seconds without a sweep, proposal or accept. They can be accepted `delay` seconds later. A sweep or a proposal
  until then ends it, a release does not: it never expires, so it says nothing about today. The same groups cannot be
  named again while they wait, or anybody could start the delay anew. Accounts: vault.

The bitmaps say who of a group signed. The signatures, 65 bytes each, are in the order of the bits, operators first.
Each group signs with exactly its quorum.

The settings, as sent and hashed: genesis hash, Stellar network id, gateway id (32 bytes each), minimum, maximum, burst,
per day, quiet, delay (u64), then the first groups. Groups are the three quorums and the three counts (one byte each),
then the names of the operators, of the co-signers and of the recovery holders (20 bytes each, ascending). Beside the
common rules of every vault: `maximum >= 2 * minimum`, and `minimum` is at least the rent of an empty account (8 909
units where that is 890 880 lamports).

Groups have at most 18 names together, operators and co-signers at most 9 signatures, recovery holders at most 9. So any
groups can be replaced by any others in one transaction. Without that, a vault could get guardians that nobody can
replace.

A sweep takes all of up to `maximum`, also what is below one unit. Of more it takes `min(maximum, units - minimum)`,
so that what stays is always a deposit of its own.

The program refuses with these numbers: 1 bad settings or groups, 2 wrong account, 3 too little, 4 done before, 5 no
quorum, 6 bad signature, 7 faster than the bucket, 8 more than is held, 9 a number left out, 10 expired or more than 7
days ahead, 11 nothing pending, 12 before quiet or delay are over, 13 already pending.

## Accounts

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/solana-accounts-dark.svg">
  <img src="../../docs/diagrams/solana-accounts.svg" alt="Sweep moves coins from a deposit address into the vault and writes a record. Release pays the recipient from the vault and leaves a paid mark for the id of the withdrawal.">
</picture>

| Account | Seeds | Data |
| --- | --- | --- |
| vault | `"vault"`, sha256(first settings) | 914 bytes, below |
| deposit address | `"deposit"`, vault, commit | none, an ordinary system account |
| record (its address is the deposit id) | `"record"`, vault, commit, number | tag 2, vault, commit, units |
| paid mark | `"paid"`, vault, id | none |

The vault account holds the coins. Its own rent never leaves it and does not count as held. Accounts are made by top
up, allocate and assign, so that coins sent to an address in advance block nothing.

A change of the groups does not change the address. The account has the same size from the start, with room for the
largest groups twice:

| Offset | Bytes | What |
| --- | --- | --- |
| 0 | 1 | tag 1 |
| 1 | 8 | units in the bucket |
| 9 | 8 | time of the bucket (i64) |
| 17 | 8 | active: time of the last sweep, proposal or accept (i64) |
| 25 | 4 | number of the guardian set, 1 at first |
| 29 | 1 | pending: 0 nothing, 1 named by the guardians, 2 by the recovery holders |
| 30 | 8 | since when it is pending (i64) |
| 38 | 144 | the settings without the groups |
| 182 | 366 | current groups, then zeros |
| 548 | 366 | pending groups, then zeros |

## What it trusts

5 of 7 operators and 2 of 3 co-signers (or whatever the settings say) for what leaves, at most `burst` at once and
`per_day` a day after that, and for who follows them. When they are silent for `quiet` seconds, a quorum of the recovery
holders, who can name others but never move a coin. Nothing else: no owner, no pause. It cannot read the genesis hash, so
it believes the one in its settings. Time is the cluster's estimate. `active` never steps back with it.

Anybody may bring signed orders again until they expire. So an older proposal can take the place of a newer one for up to
7 days: guardians should accept soon, and only sign to accept the groups they want. Recovery holders who signed for two
different groups can have their delay started anew with them, until both orders expire.

A payment to an account that does not exist yet has to be at least the rent of an empty account, or the cluster
refuses it: the gateway's `minimum` must not be lower than the vault's.

## On a cluster

The program's address is in `program-id.txt`. Its keypair is not in the repository: it is in
`~/.config/toketoke/solana/program-2.json`, mode 600, and is needed to put the program on a cluster:

```sh
solana program deploy --final --url <cluster> \
  --program-id ~/.config/toketoke/solana/program-2.json vault.so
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

As the program's tests measured them, in a transaction with the two instructions that set the limit and the price of
compute units. A transaction has at most 1 232 bytes. The first two columns are for the test guardians (5 of 7, 2 of 3,
recovery 3 of 5) and their successors (3 of 5, 3 of 4, 2 of 3), the next two for a change to groups as large as the
first ones, the last two for 18 names and 9 signatures on both sides.

| Call | Bytes | Compute units | Bytes, as large | Units, as large | Bytes, largest | Units, largest |
| --- | --- | --- | --- | --- | --- | --- |
| create | 740 | 9 102 | 740 | 9 102 | 800 | 7 852 |
| sweep, the first | 859 | 195 726 | 859 | 195 726 | 989 | 246 371 |
| sweep, a later one | 892 | 201 836 | 892 | 201 836 | 1 022 | 247 981 |
| release | 887 | 186 311 | 887 | 186 311 | 1 017 | 236 956 |
| refund | 354 | 3 319 | 354 | 3 319 | 354 | 3 319 |
| propose | 969 | 182 552 | 1 029 | 182 754 | 1 219 | 233 649 |
| accept | 658 | 157 403 | 723 | 182 812 | 853 | 233 707 |
| recover | 707 | 81 642 | 767 | 81 844 | 827 | 82 314 |

A refund has 450 bytes if another account pays the fee. **Every call with signatures has to ask for its compute units**,
because 200 000 is what it gets by itself. Each further try for an address adds 1 500, so ask for 60 000 and 26 000 for
each signature, and for 30 000 without signatures.

The caller pays the rent and it stays in the accounts. In lamports:

| Account | Bytes | At 6 960 a byte | On devnet, 2 575 a byte on 31 December 2026 |
| --- | --- | --- | --- |
| record of a sweep | 73 | 1 398 960 | 517 575 |
| paid mark of a release | 0 | 890 880 | 329 600 |
| vault | 914 | 7 252 320 | 2 683 150 |
| program, 49 120 bytes of code | 49 201 in two accounts | 344 220 720 | 127 351 775 |

So a new deployment with one vault costs about 0.130 SOL on devnet and 0.352 SOL at the full rate, and the fees.

## Testing

`./test.sh` does everything: format, lints, a fresh build, the program's tests against it, and the client against a
`solana-test-validator` that the test starts and stops. There it also deploys the program as above, because a program
that a validator starts with is not held to the rules for new ones.

**`vault.so` is what this source gives on Linux x86-64**, and there the test compares every byte. Solana's tools bring
a compiled standard library that differs a little between systems, so a Mac makes a program that does the same and
is not identical. After a change of the source, take `vault.so` from the failed job of the pull request and write its
SHA-256 into `vault.so.sha256`.
