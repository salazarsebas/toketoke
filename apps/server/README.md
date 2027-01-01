# Server

The public API (`docs/api/openapi.yaml`), the guardian relay under `/relay/v1`, the worker that carries transfers
from one chain to the other, and the files of the website, in one program.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/server-parts-dark.svg">
  <img src="../../docs/diagrams/server-parts.svg" alt="Website, API and relay answer browsers, other programs and guardians. The worker reads and writes the five networks. They talk through PostgreSQL alone.">
</picture>

```sh
cargo run -p toketoke-server
```

It needs PostgreSQL, Stellar RPC and either a signet Esplora or a Bitcoin node. It applies its migrations at start,
answers `/healthz` while it runs and `/readyz` while the database answers, logs JSON to standard output and stops
cleanly on SIGINT or SIGTERM. Several copies may run at once, and any of them may be killed at any moment.

## What a transfer goes through

The worker stores every state before anybody can see it. Nothing is called `completed` before the network at the other
end has confirmed it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/diagrams/transfer-states-dark.svg">
  <img src="../../docs/diagrams/transfer-states.svg" alt="The states of a transfer, from waiting for a payment to completed, and the ones it can stop at.">
</picture>

## Sending to Stellar

A transaction that was sent to Stellar is looked at every second, and once it is over the jobs that wait for it run at
once. So does a route when the last signature of its guardians comes in. All calls come from one account, which gets one
transaction into each ledger, about ten a minute.

## Thruput

For XLM on Thruput the server only watches locks. Proving them is the work of `thruput/relay`, which anybody can run. Burns
there are numbered, so none is missed, and each is read again until it is paid. If it is another one then, because a server
of Thruput was wrong, the signatures for it are dropped. Guardians get `{escrow, number}` in `burns` of their work, hand in to
`/relay/v1/burn-attestations`, and with both quorums the server calls `release`. A burn that the escrow refuses is tried
again after 10 minutes, one above the limit as soon as there is room.

## Reading Bitcoin

Deposits, the reserve and the coins of payouts come from mined blocks, read one by one, so the number of requests
does not grow with the number of deposit addresses. An empty database starts at the light client's checkpoint from
`DEPLOYMENT_FILE`, or about a week behind the tip without one. The mempool is only asked about addresses made in
the last hours, a few per pass. A payout that waits more than three blocks gets a child that pays twice the rate.
A block reward counts as arrived, and can be spent, after 100 confirmations.

## Sending webhooks

A trigger stores a delivery in the same transaction that changes a status, so a crash loses none. Deliveries run beside
everything else, at most 16 at once and 2 to one host, and a slow receiver holds up nothing but itself. The name of a
receiver is resolved on every attempt and only a public address is called. Anything but a 2xx within 5 seconds is tried
again, 11 attempts in about a day.

## Settings

All of them are environment variables. `.env.example` lists the ones without a default.

| Name | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | required | PostgreSQL. One per deployment: with other gateways in the deployment file the server does not start on a database that knows earlier ones |
| `BRIDGE_CONTRACT` | required | id of the bridge contract, the others are read from it |
| `RELAYER_SECRET` | required, secret | Stellar seed that sends and pays for contract calls |
| `FEE_WALLET_SECRET` | required, secret | hex key of the Bitcoin wallet that pays payout fees |
| `STELLAR_RPC_URL` | `https://soroban-testnet.stellar.org` | |
| `STELLAR_PASSPHRASE` | testnet | |
| `BITCOIN_URL` | the signet servers of mempool.space and blockstream.info | Esplora, or a node as `http://user:password@host:port`. Several with commas between them: when one gives no answer the next is read, and a payout goes to each until one takes it |
| `BITCOIN_NETWORK` | `signet` | `signet` or `regtest` |
| `BITCOIN_FEE_RATE` | `2` | satoshis per virtual byte of a payout |
| `BITCOIN_FEE_RATE_MAX` | `50` | the most a payout that waits is raised to |
| `RELAY_CACHE_MS` | `3000` | how old the guardians' work list may be |
| `DEPLOYMENT_FILE` | none | `deployments/<environment>.json`, names the guardians and the routes |
| `ETH_RPC_URL`, `SOL_RPC_URL`, `STRK_RPC_URL` | none | the server of a route's network. A route without its URL is off |
| `ETH_KEY`, `SOL_KEY`, `STRK_KEY` | none, secret | 32 bytes hex, our account there that pays for sweeps and releases |
| `THRUPUT_RPC_URL` | none | a server of Thruput. Without it, or without `thruput` in `DEPLOYMENT_FILE`, `/v1/thruput` is off. It needs no key there |
| `ROLES` | `api,worker` | which of the two this copy does |
| `PORT` | `8080` | |
| `BIND` | `0.0.0.0:$PORT` | |
| `DATABASE_CONNECTIONS` | `8` | |
| `WEB_DIR` | none | folder of the built website |
| `TRUST_PROXY` | `false` | take the caller's address from the last `X-Forwarded-For` entry |
| `READS_PER_MINUTE` | `600` | per address |
| `WRITES_PER_MINUTE` | `60` | per address, and also for looking up a transaction. The relay allows 600, and 60 wrong signatures |
| `CONNECT_SOURCES` | none | more origins for `connect-src` of the content security policy |
| `RUST_LOG` | `info` | |

## Tests

```sh
TEST_DATABASE_URL=postgres://postgres@127.0.0.1:5432/postgres cargo test -p toketoke-server --all-features
```

Without `TEST_DATABASE_URL` the tests that need a database do nothing. They run against made up chains and check
answers against the openapi file, kill the worker at every call to a chain, lose the answers of sent transactions
and run two workers at once.

## Load

The three most used reads, 50 concurrent clients for 15 seconds each, release build against made up chains with
200 stored transfers, server, PostgreSQL and k6 on one Apple M5 (10 cores). Errors: none.

| Read | Requests per second | p50 | p95 | p99 | Memory | CPU of one core |
|---|---|---|---|---|---|---|
| `/v1/status` | 12,400 | 3.9 ms | 4.5 ms | 4.9 ms | 14 MB | 165% |
| `/v1/transfers/{id}` | 14,889 | 3.3 ms | 3.8 ms | 4.2 ms | 15 MB | 166% |
| `/v1/transfers?address=` | 6,427 | 7.7 ms | 8.6 ms | 9.1 ms | 18 MB | 181% |

The limits on requests per address were off for this. `load/run.sh` repeats the measurement and prints this table. With
the real chains and nobody asking, the server takes 18 MB, and ten guardians in one process take 10 MB.

A build with `--features fake` runs against the made up chains when `FAKE_CHAINS` is set.
