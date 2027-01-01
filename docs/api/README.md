# Quickstart

From nothing to a first test transfer between Bitcoin signet and Stellar testnet. Test money only. ETH, SOL and STRK work through the same API and SDK, and [the SDK's page](../../packages/sdk/README.md) shows a transfer. XLM to Thruput has [paths of its own](openapi.yaml), under `/v1/thruput`.

The contract is [openapi.yaml](openapi.yaml), the TypeScript client is [packages/sdk](../../packages/sdk/README.md), and the scripts used here are in [examples](../../examples).

## 1. Try it offline (2 minutes)

You need [bun](https://bun.sh).

```sh
bun install
cd examples && bun run test
```

This runs the deposit example and the address check against a stand-in that holds no funds and reports invented transfers.

## 2. What you need for a real transfer

| What | Where from |
| --- | --- |
| The address of a server (`API_URL`, default `http://localhost:8080`) | Ours is `https://toketoke.up.railway.app`. Any other one comes from whoever runs it |
| The id of the bridge contract (`BRIDGE_ID`) | `deployments/` in this repository, never the API |
| A Stellar testnet account | `https://friendbot.stellar.org?addr=G...` funds it |
| A trustline to `tkBTC` on that account | Any Stellar wallet or the Stellar CLI. The issuer is in `GET /v1/assets`, compare it with `deployments/` |
| Signet bitcoin and an ordinary `tb1q` address | A signet wallet and a public signet faucet |

Check the server with `curl $API_URL/v1/status`.

## 3. Deposit

```sh
cd examples
BRIDGE_ID=C... STELLAR_RECIPIENT=G... BTC_REFUND=tb1q... bun deposit.ts 0.0001
```

It prints a signet address. Send the amount there. Three confirmations take about half an hour, then tkBTC arrives, less the fee of 0.10% and at least 500 sats. The smallest deposit is 5,000 sats.

Without a trustline the deposit is not delivered. Add the trustline and it is tried again, as long as the deposit is under 1,008 blocks old (about a week).

Keep the witness script it prints. If nobody ever moves the deposit, the key of `BTC_REFUND` can take it back after 4,320 blocks (about a month) with that script. Ordinary wallets cannot build that transaction. [`take-back.ts`](../../examples/take-back.ts) does, and needs none of our servers.

## 4. Withdraw

```sh
BRIDGE_ID=C... STELLAR_SECRET=S... BTC_RECIPIENT=tb1q... bun withdraw.ts 0.0001
```

The script signs one call, `bridge.request`, with a key that never leaves your machine. The amount includes the fee, and what arrives has to be at least 5,000 sats. Until the payout is approved, `bridge.cancel` with the withdrawal id returns the tokens to you without our server. The payout's Bitcoin transaction id is fixed from approval on, and it is final after three confirmations. Payouts from 1 BTC wait 6 hours.

## 5. Check an address without our server

```sh
BRIDGE_ID=C... bun check-address.ts G... tb1q... <salt> <address you were given>
```

It reads the keys from the bridge contract through a Stellar RPC you choose and computes the address. The salt is in `next_action.deposit_address.derivation.salt`.

## 6. Count the reserve without believing us

```sh
API_URL=... DEPLOYMENT=../deployments/testnet.json bun count-reserve.ts
```

For Bitcoin it asks an explorer and the bridge contract about every coin, adds up the ones on which both agree, and compares the sum with the tokens that exist and the withdrawals that wait. The server only says at which addresses to look, so it can hide a coin and cannot invent one. For the vaults on Ethereum, Solana and Starknet it asks a public node what each holds and does not need the server. Every asset ends with `COVERED` or `SHORT`, and the exit code is 1 if one of them is short. `BRIDGE_ID=C...` instead of the file counts Bitcoin alone.

## Webhooks

Instead of polling, give a public `https` address as `webhook_url` when you create a transfer. The answer has `webhook_secret` once: store it. The server then sends one POST for each change of status, with the transfer as the body. [openapi.yaml](openapi.yaml) says what is sent and how often it is tried again.

Check the signature on the body exactly as received, before you parse it:

```ts
import { verifyWebhook } from "toketoke";

async function receive(request: Request, secret: string): Promise<Response> {
  const body = await request.text();
  if (!(await verifyWebhook({ secret, headers: request.headers, body })))
    return new Response(null, { status: 401 });
  const transfer = JSON.parse(body);
  // Keep it only if transfer.version is above the one you have.
  return new Response(null, { status: 204 });
}
```

Without the SDK: it is the scheme of [Standard Webhooks](https://www.standardwebhooks.com), so its libraries work, or:

```js
const key = Buffer.from(secret.slice("whsec_".length), "base64");
const signed = `${headers["webhook-id"]}.${headers["webhook-timestamp"]}.${body}`;
const ours = "v1," + createHmac("sha256", key).update(signed).digest("base64");
const good = headers["webhook-signature"].split(" ").some(
  (theirs) => theirs.length === ours.length && timingSafeEqual(Buffer.from(theirs), Buffer.from(ours)),
);
// Also refuse a webhook-timestamp more than five minutes from now.
```

A webhook tells you to look, it moves nothing. Check money on the chains.

## Ethereum, Solana and Starknet

A server whose deployment file lists `routes` also moves ETH, SOL and STRK of their test networks. `GET /v1/assets` and `/v1/routes` say which. The requests are the same:

```sh
curl $API_URL/v1/transfers -H 'content-type: application/json' -d '{
  "asset": "eth", "source_chain": "eip155:11155111", "destination_chain": "stellar:testnet",
  "amount": { "units": "10000000000000000", "decimals": 18 },
  "recipient": "G...", "refund_address": "0x..." }'
```

A deposit answers with `send_to_address`. Send from any wallet: the address commits to your recipient and to your refund address, and what is sent there can only go into the vault or back to that address. Your Stellar account needs a trustline to the token (`tkETH`, `tkSOL`, `tkSTRK`).

**`refund_address` has to be one whose key you hold**, not the address of an exchange you pay from. As long as the vault has not taken the coins, that key takes them back, and nobody can refuse it: `refund` in the answer is the call to sign, and [`take-back-vault.ts`](../../examples/take-back-vault.ts) makes it without our server.

To pay into an account that an exchange shares among its customers, add `"memo": "1234"`, or give the `M...` address that the exchange shows you. The memo is a number of 64 bits. Text memos do not work.

The other way, the request has `sender` and `recipient` and the answer is one call, `gateway.withdraw`. It burns the tokens at once. **Unlike a bitcoin withdrawal it cannot be cancelled.**

For these routes you trust more: Stellar does not check those chains itself. It believes a quorum of the operators and one of the co-signers that a deposit happened, and the same two groups can release what a vault holds, up to its daily limit.

## XLM on Thruput

If the server serves it, `GET /v1/thruput` has the addresses, limits and fees. There are no transfers here. You make the calls yourself:

- **To Thruput**: `lock` on the escrow. Anybody can prove it there, no guardian takes part, and `GET /v1/thruput/locks/{id}` says when the tokens are made.
- **Back**: `burn` on the token. The same two groups of guardians sign, then the escrow pays. `GET /v1/thruput/burns/{number}` says how far it is. A burn cannot be taken back, and it waits for as long as the recipient does not exist on Stellar.

[thruput/README.md](../../thruput/README.md) says what you trust in each direction.

## What you have to trust

- **The guardians.** Five of seven operators and two of three co-signers release the reserve together. If both groups are compromised, it can be stolen. If they disappear, a third group can return it after about six months. No single key can close the way out.
- **On this test network one party runs all of them.** It shows that the software works and says nothing about decentralization.
- **The code.** Nobody independent has audited it. The contracts cannot be upgraded and there is no administrator, so a fault is fixed only by a new deployment.
- **The bridge id and your Stellar RPC.** The address check is as good as both. Name two RPC providers and they have to agree.
- **Bitcoin signet.** Its blocks are signed by the signet operators, and the light client on Stellar accepts what they sign.
- **Our server, for information only.** It cannot redirect a deposit you computed or a call you built. It can be down, late or wrong about status, quotes, limits and reserves. Check those on both chains.
- **Availability.** A watcher can stop new credits or payouts. Stops do not block `cancel`.

Not in this release: contract upgrades, mainnet, any chain besides Stellar, Bitcoin and the routes above, exchange memos for bitcoin.
