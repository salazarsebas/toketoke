// Into Stellar testnet: bitcoin from signet, or the coin of a vault.
//
//   API_URL=... BRIDGE_ID=C... STELLAR_RECIPIENT=G... BTC_REFUND=tb1q... bun deposit.ts 0.0001
//   API_URL=... DEPLOYMENT=testnet.json STELLAR_RECIPIENT=G... REFUND_ADDRESS=0x... \
//     bun deposit.ts 0.01 eth
//
// The recipient needs a trustline for the token. BTC_REFUND is any ordinary address of yours.
// REFUND_ADDRESS is an address on the vault's network that you can sign with, never one of an
// exchange: it can take the coins back for as long as nothing was swept. MEMO, if set, names
// your customer at the recipient, as an exchange asks for it.
// DEPLOYMENT is the deployment file from the documentation, never from the API.
import { readFileSync } from "node:fs";

import {
  chains,
  formatAmount,
  parseAmount,
  type PinnedRoute,
  Toketoke,
} from "toketoke";

function env(name: string, fallback?: string): string {
  const value = process.env[name] ?? fallback;
  if (!value) throw new Error(`set ${name}`);
  return value;
}

const [amount = "0.0001", asset = "btc"] = process.argv.slice(2);
const file = process.env["DEPLOYMENT"];
const deployment = file
  ? (JSON.parse(readFileSync(file, "utf8")) as {
      stellar: { passphrase: string };
      routes: PinnedRoute[];
    })
  : undefined;
const route = deployment?.routes.find((r) => r.asset === asset);
if (asset !== "btc" && !route)
  throw new Error(`set DEPLOYMENT to a file with a route for ${asset}`);

const toketoke = new Toketoke({
  baseUrl: env("API_URL", "http://localhost:8080"),
  rpc: env("RPC_URL", "https://soroban-testnet.stellar.org"),
  ...(deployment && {
    routes: deployment.routes,
    passphrase: deployment.stellar.passphrase,
  }),
  // From the documentation, never from the API.
  ...(!route && { bridge: env("BRIDGE_ID") }),
});

const { id, instructions } = await toketoke.createTransfer({
  asset,
  source_chain: route?.chain ?? chains.bitcoinSignet,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount(amount, route?.decimals ?? 8),
  recipient: env("STELLAR_RECIPIENT"),
  refund_address: env(route ? "REFUND_ADDRESS" : "BTC_REFUND"),
  ...(process.env["MEMO"] && { memo: process.env["MEMO"] }),
});
if (
  instructions?.type !== "send_to_address" &&
  instructions?.type !== "send_to_vault"
)
  throw new Error("no address to send to");

console.log(
  `Send ${formatAmount(instructions.amount)} ${asset.toUpperCase()} to ${instructions.address}`,
);
// If nobody credits a bitcoin deposit, your refund key takes it back: put these lines in a
// file and give it to take-back.ts.
if (instructions.type === "send_to_address")
  console.log(`Deposit address: ${instructions.address}
Return address:  ${env("BTC_REFUND")}
Witness script:  ${instructions.witnessScript}`);
// The same for a vault: put this line in a file and give it to take-back-vault.ts.
else
  console.log(
    `Way back: ${JSON.stringify({ asset, address: instructions.refund.address, inner: instructions.refund.inner })}`,
  );

const done = await toketoke.waitForTransfer(id, {
  onUpdate: (t) =>
    console.log(t.status, t.step ?? "", t.destination_transaction?.hash ?? ""),
});
console.log(done.status, done.reason ?? "");
