# toketoke

Move bitcoin, ether, SOL and STRK into and out of Stellar, and check every step yourself. For Node 22.18 or newer, bun and browsers. The only runtime dependencies are the hashes and curves of `@noble` and `@scure`, pinned. Test networks only, not audited.

```ts
import { chains, parseAmount, Toketoke } from "toketoke";

const toketoke = new Toketoke({
  baseUrl: "https://toketoke.up.railway.app", // or your own server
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

## Ether, SOL and STRK

One vault contract per network holds the coins, and one gateway contract on Stellar per vault creates and burns its token. Pin the routes of the deployment file, and name an RPC server of your own:

```ts
import deployment from "./testnet.json" with { type: "json" }; // from the documentation

const toketoke = new Toketoke({
  baseUrl: "https://toketoke.up.railway.app", // or your own server
  rpc: "https://soroban-testnet.stellar.org",
  routes: deployment.routes,
});

const { instructions } = await toketoke.createTransfer({
  asset: "eth",
  source_chain: chains.ethereumSepolia,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount("0.01", 18),
  recipient: "G...", // or "M...", or "G..." with `memo`
  refund_address: "0x...", // yours, on Ethereum: you have to be able to sign with it
});
if (instructions?.type === "send_to_vault") {
  show(instructions.address); // computed here
  keep(instructions.refund); // the way back
}
```

Before an address is shown, the gateway's config is read from Stellar and has to name the pinned network, vault, asset and token, and the address is computed from the vault, your own recipient, memo and refund address. The smallest deposit is the vault's, from the pinned rules. A withdrawal has a `sender`, a `recipient` on the other network and 7 decimals; its instructions are the call to `gateway.withdraw`, which carries `max_fee`, the most the gateway may keep. It is refused with reason `fee_too_high` if it is above what the gateway announces, or above your own `maxFee` if you pass one to `createTransfer`. Amounts are whole units of the token on Stellar (`stellarUnits`). For a gateway on another Stellar network than testnet, set `passphrase`.

What differs from Bitcoin: no contract on Stellar checks these chains, you believe 5 of 7 operators and 2 of 3 co-signers. And the way back of a deposit is short: for as long as it waits at the deposit address, the refund address can take it all back with `instructions.refund.call`, without anybody's permission. Once the vault has swept it, it cannot. `refundable` on a transfer is what the server says about that. `examples/take-back-vault.ts` sends the call on all three networks.

| Without the API | What it does |
| --- | --- |
| `readVault(bridge, { rpc })` | The vault's keys, refund delay and smallest deposit, from the contract |
| `depositAddress(terms, vault)` | The deposit address and its witness script |
| `withdrawalId(owner, salt)` | The id `bridge.cancel` takes |
| `withdrawalRequest(terms)` | Contract, function and arguments of a withdrawal |
| `depositId(txid, vout)` | The bridge's id of a deposit |
| `commit(terms)` | The 32 bytes a deposit address stands for |
| `vaultAddress(route, commit)` | The deposit address of a vault |
| `vaultCommit(terms)` | What a deposit address stands for: recipient, memo and refund address |
| `refundCall(route, { inner, refund })` | The transaction that takes a deposit back |
| `stellarRecipient(recipient, memo?)` | The account and memo that an `M...` address or a memo name |
| `readGateway(gateway, { rpc })` | The gateway's network, vault, asset, token, limits and fees |
| `gatewayFee(gateway, direction, units)` | The fee now, and the highest that is announced |
| `gatewayWithdrawal(terms)` | Contract, function and arguments of `gateway.withdraw` |
| `verifyWebhook({ secret, headers, body })` | Whether a webhook is ours and recent, from the body exactly as received |
| `parseAddress(chain, text)` | An address of Ethereum, Solana or Starknet as 32 bytes, or a `TypeError` |

Deposit instructions also carry what you need to keep or show, all read from the contract: `witnessScript`, `refundAfter`, the thresholds of both groups (`operators`, `cosigners`) and `minimum`. A smaller amount is a `VerificationError` with reason `below_minimum` and no address. Store the witness script: with it, the key of your refund address takes back a deposit that was never credited (`examples/take-back.ts`). A pinned `vault` needs `minimum` too.

Amounts have 8 decimals for a deposit and 7 for a withdrawal; anything else is a `RangeError` before anything is sent. When you repeat `createTransfer` for an order, store the id from the first time and pass it as `expectedId`: another transfer is refused with reason `wrong_transfer`.

Errors: `ApiError` (`status`, `code`, `requestId`, `retryAfter`, `fields`), `ConnectionError`, and `VerificationError` with a `reason`. On the last one, show no address and sign nothing. Wrong arguments of your own throw `TypeError` or `RangeError`.

The package ships TypeScript sources: set `allowImportingTsExtensions` if your compiler complains about `.ts` imports.

Size, minified and gzipped (`bun run size`): 11.2 kB for everything that is loaded at once, 3.7 kB for the Bitcoin address check alone. Each other network is loaded with `import()` when first used, if your bundler splits code, and brings the page to 16.1 kB (Ethereum), 26.4 kB (Starknet) or 29.6 kB (Solana).

Tests: `bun run test` runs the same cases in bun, Node and Chromium against `test/mock.ts`, which is checked against `docs/api/openapi.yaml`.
