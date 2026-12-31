# toketoke

Move bitcoin into and out of Stellar, and check every step yourself. For Node 22.18 or newer, bun and browsers. No runtime dependencies. Test networks only, not audited.

```ts
import { chains, parseAmount, Toketoke } from "toketoke";

const toketoke = new Toketoke({
  baseUrl: "http://localhost:8080",
  bridge: "C...", // from the documentation, never from the API
  rpc: "https://soroban-testnet.stellar.org", // yours
});

const { id, instructions } = await toketoke.createTransfer(
  {
    asset: "btc",
    source_chain: chains.bitcoinSignet,
    destination_chain: chains.stellarTestnet,
    amount: parseAmount("0.0001", 8), // { units: 10000n, decimals: 8 }
    recipient: "G...",
    refund_address: "tb1q...", // any ordinary address of the depositor
  },
  { idempotencyKey: "order-1042" },
);
if (instructions?.type === "send_to_address") show(instructions.address); // computed here
const transfer = await toketoke.waitForTransfer(id);
```

A withdrawal is the same call with the chains swapped, a `sender`, and 7 decimals. Its instructions are the call to `bridge.request` for the wallet to sign, with each argument as a base64 `ScVal`.

Everything defaults to Bitcoin signet. For a bridge on a regtest chain of your own, set `bitcoinNetwork: "regtest"` and use `chains.bitcoinRegtest`; each refuses the addresses of the other.

| Without the API | What it does |
| --- | --- |
| `readVault(bridge, { rpc })` | The vault's keys, refund delay and smallest deposit, from the contract |
| `depositAddress(terms, vault)` | The deposit address and its witness script |
| `withdrawalId(owner, salt)` | The id `bridge.cancel` takes |
| `withdrawalRequest(terms)` | Contract, function and arguments of a withdrawal |
| `depositId(txid, vout)` | The bridge's id of a deposit |

Deposit instructions also carry what you need to keep or show, all read from the contract: `witnessScript`, `refundAfter`, the thresholds of both groups (`operators`, `cosigners`) and `minimum`. A smaller amount is a `VerificationError` with reason `below_minimum` and no address. Store the witness script: with it, the key of your refund address takes back a deposit that was never credited (`examples/take-back.ts`). A pinned `vault` needs `minimum` too.

Amounts have 8 decimals for a deposit and 7 for a withdrawal; anything else is a `RangeError` before anything is sent. When you repeat `createTransfer` for an order, store the id from the first time and pass it as `expectedId`: another transfer is refused with reason `wrong_transfer`.

Errors: `ApiError` (`status`, `code`, `requestId`, `retryAfter`, `fields`), `ConnectionError`, and `VerificationError` with a `reason`. On the last one, show no address and sign nothing. Wrong arguments of your own throw `TypeError` or `RangeError`.

The package ships TypeScript sources: set `allowImportingTsExtensions` if your compiler complains about `.ts` imports.

Size, minified and gzipped: 6.6 kB for everything, 3.6 kB for the address check alone (`bun run size`).

Tests: `bun run test` runs the same cases in bun, Node and Chromium against `test/mock.ts`, which is checked against `docs/api/openapi.yaml`.
