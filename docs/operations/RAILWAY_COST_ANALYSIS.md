# What hosting the testnet release on Railway costs

Date: 2026-12-31. Nothing is deployed on Railway yet, so every usage figure is
an estimate and no bill has confirmed it.

**Expected: 5 USD a month**, the price of the Hobby plan, which includes 5 USD
of usage. If every service sat at its memory limit all month, usage would be
about 5 to 6 USD and the bill the same amount.

## Prices

From <https://docs.railway.com/pricing/plans>, read on 2026-12-31.

| | Price |
| --- | --- |
| Hobby plan | 5 USD a month, includes 5 USD of usage |
| Memory | 10 USD per GB and month |
| CPU | 20 USD per vCPU and month |
| Traffic sent | 0.05 USD per GB |
| Volume and its backups | 0.15 USD per GB and month |

Builds and received traffic cost nothing.

## Per service

USD for one month.

| Service | Memory limit | Expected memory | Expected | At the limit |
| --- | --- | --- | --- | --- |
| `server` | 96 MB | 40 MB | 0.39 | 0.94 |
| `guardians`, ten keys in one process | 96 MB | 40 MB | 0.39 | 0.94 |
| `postgres` | 256 MB | 150 MB | 1.46 | 2.50 |
| CPU, all three, 0.01 vCPU expected | | | 0.20 | 0.60 |
| Volumes (database, guardian journals) under 1 GB | | | 0.15 | 0.23 |
| Backups of both volumes | | | 0.10 | 0.20 |
| Traffic sent, up to 8 GB (one request a second) | | | 0.40 | 0.40 |
| **Usage** | | | **3.09** | **5.81** |

On a developer's machine the running lab used 3 MB for the server, 2 MB for
each guardian process and 45 MB for PostgreSQL. Railway also bills the file
cache, which these figures leave out, hence the higher estimates above.

## Outside Railway

| | Cost on the test network |
| --- | --- |
| Stellar testnet RPC, friendbot, signet explorers | free, public, without any promise of availability |
| XLM for fees and storage, signet coins | free |
| Domain | optional, about 12 USD a year. Without it, a `railway.app` address |
| GitHub CI for a public repository | free |

## What this does not cover

* Operators and co-signers run by other people, their nodes and their machines.
* Audits.
* A second region, a standby database, or a copy of the backups outside Railway.
* Mainnet: paid RPC, real fees and real storage rent.
* More traffic. 100 uncached requests a second would send about 800 GB a month,
  40 USD.

## When it stops being enough

* Usage above 1.20 USD in the first week.
* PostgreSQL killed for memory, or its volume above 700 MB.
* More than a few requests a second all month.
* The first outside operator, or any real money.

The lowest hard limit Railway accepts is 10 USD, and it stops every service of
the workspace. Set it anyway, with an email alert at 5 USD.
