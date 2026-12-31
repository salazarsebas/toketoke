// Bitcoin signet to Stellar testnet.
//
//   API_URL=... BRIDGE_ID=C... STELLAR_RECIPIENT=G... BTC_REFUND=tb1q... bun deposit.ts 0.0001
//
// The recipient needs a trustline for tkBTC. BTC_REFUND is any ordinary address of yours.
import { chains, formatAmount, parseAmount, Toketoke } from "toketoke";

function env(name: string, fallback?: string): string {
  const value = process.env[name] ?? fallback;
  if (!value) throw new Error(`set ${name}`);
  return value;
}

const toketoke = new Toketoke({
  baseUrl: env("API_URL", "http://localhost:8080"),
  bridge: env("BRIDGE_ID"), // from the documentation, never from the API
  rpc: env("RPC_URL", "https://soroban-testnet.stellar.org"),
});

const { id, instructions } = await toketoke.createTransfer({
  asset: "btc",
  source_chain: chains.bitcoinSignet,
  destination_chain: chains.stellarTestnet,
  amount: parseAmount(process.argv[2] ?? "0.0001", 8),
  recipient: env("STELLAR_RECIPIENT"),
  refund_address: env("BTC_REFUND"),
});
if (instructions?.type !== "send_to_address")
  throw new Error("no address to send to");

console.log(
  `Send ${formatAmount(instructions.amount)} signet BTC to ${instructions.address}`,
);
// If nobody credits the deposit, your refund key takes it back: put these lines in a file
// and give it to take-back.ts.
console.log(`Deposit address: ${instructions.address}
Return address:  ${env("BTC_REFUND")}
Witness script:  ${instructions.witnessScript}`);

const done = await toketoke.waitForTransfer(id, {
  onUpdate: (t) =>
    console.log(t.status, t.step ?? "", t.destination_transaction?.hash ?? ""),
});
console.log(done.status, done.reason ?? "");
