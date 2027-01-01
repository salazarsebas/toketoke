# What hosting the testnet release on Railway costs

Date: 2027-01-01. Nothing was deployed on Railway when this was written. The figures come from the
lab with all four networks on a developer's machine, and no bill has confirmed
them.

**Expected: 5 USD a month**, the price of the Hobby plan, which includes 5 USD
of usage. We expect to use about 4.65 USD of it. If every service sat at its
limit all month, usage and the bill would be about 9.05 USD. Other projects of
the same workspace share the 5 USD.

## Prices

From <https://docs.railway.com/pricing/plans>, read on 2026-12-31.

| | Price |
| --- | --- |
| Hobby plan | 5 USD a month, includes 5 USD of usage |
| Memory | 10 USD per GB and month |
| CPU | 20 USD per vCPU and month |
| Traffic sent | 0.05 USD per GB |
| Volume and its backups | 0.15 USD per GB and month |

Builds, received traffic and traffic between the services of a project cost
nothing.

## Per service

USD for one month, with Bitcoin, Ethereum, Solana, Starknet and Thruput.

| Service | Memory limit | Expected memory | Expected | At the limit |
| --- | --- | --- | --- | --- |
| `server` | 96 MB | 40 MB | 0.39 | 0.94 |
| `guardians`, ten keys in one process | 96 MB | 40 MB | 0.39 | 0.94 |
| `relay`, for Thruput | 128 MB | 30 MB | 0.29 | 1.25 |
| `postgres` | 256 MB | 150 MB | 1.46 | 2.50 |
| CPU, all four, 0.05 vCPU expected | | | 1.00 | 1.60 |
| Volumes (database, guardian journals, waiting locks) under 1 GB | | | 0.15 | 0.23 |
| Backups of both volumes | | | 0.10 | 0.20 |
| Questions to the five networks, 15 GB sent | | | 0.75 | 1.00 |
| Visitors, 2 GB sent. 8 GB are one request a second | | | 0.10 | 0.40 |
| **Usage** | | | **4.63** | **9.06** |

What the lab used with nobody visiting, measured over 40 seconds:

| | Memory with file cache | CPU |
| --- | --- | --- |
| `server` | 7 MB | 0.009 vCPU |
| each of two guardian processes | 4 MB | under 0.001 vCPU |
| `postgres` | 74 to 89 MB | 0.016 vCPU |
| `relay`, on its own in a container | 22 MB, and 62 MB while it proves a large ledger | under 0.001 vCPU |

A vCPU in a data center is slower than a core of that machine, so the table
above counts twice the processor time.

**The networks are the largest part of the traffic.** Every five seconds the
server asks each of them, and Stellar, what is new. That is 4.8 kB a second or
13 GB a month, whether or not anybody uses the bridge. It was 18 GB before the
server remembered for a minute which guardians sign, instead of asking for each
network on every round.

Against the public test networks the same server sent less: 2.4 kB a second or
6 GB a month, measured over one minute with all four routes open. The estimate
stays at the higher figure until a longer run confirms the lower one.

## Outside Railway

| | Cost on the test network |
| --- | --- |
| RPC servers of the four test networks, friendbot, signet explorers | free, public, without any promise of availability |
| XLM, ETH, SOL and STRK for fees and storage, signet coins | free, from faucets |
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
