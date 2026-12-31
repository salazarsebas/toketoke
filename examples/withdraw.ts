// Stellar testnet to Bitcoin signet. The key stays in this script and only ever signs the
// call that the SDK built from your own inputs.
//
//   API_URL=... BRIDGE_ID=C... STELLAR_SECRET=S... BTC_RECIPIENT=tb1q... bun withdraw.ts 0.0001
import {
  Contract,
  Keypair,
  Networks,
  rpc,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";
import { chains, parseAmount, Toketoke } from "toketoke";

function env(name: string, fallback?: string): string {
  const value = process.env[name] ?? fallback;
  if (!value) throw new Error(`set ${name}`);
  return value;
}

const key = Keypair.fromSecret(env("STELLAR_SECRET"));
const server = new rpc.Server(
  env("RPC_URL", "https://soroban-testnet.stellar.org"),
);
const toketoke = new Toketoke({
  baseUrl: env("API_URL", "http://localhost:8080"),
  bridge: env("BRIDGE_ID"),
});

const { id, instructions } = await toketoke.createTransfer({
  asset: "btc",
  source_chain: chains.stellarTestnet,
  destination_chain: chains.bitcoinSignet,
  amount: parseAmount(process.argv[2] ?? "0.0001", 7),
  sender: key.publicKey(),
  recipient: env("BTC_RECIPIENT"),
});
if (instructions?.type !== "invoke_stellar_contract")
  throw new Error("nothing to sign");

const args = instructions.arguments.map((a) =>
  xdr.ScVal.fromXDR(a.value, "base64"),
);
const draft = new TransactionBuilder(await server.getAccount(key.publicKey()), {
  fee: "1000000",
  networkPassphrase: Networks.TESTNET,
})
  .addOperation(
    new Contract(instructions.contract).call(instructions.function, ...args),
  )
  .setTimeout(120)
  .build();
const transaction = await server.prepareTransaction(draft);
transaction.sign(key);
const sent = await server.sendTransaction(transaction);
if (sent.status === "ERROR") throw new Error("Stellar refused the transaction");
console.log(
  `requested in ${sent.hash}, withdrawal ${instructions.withdrawalId}`,
);

const done = await toketoke.waitForTransfer(id, {
  onUpdate: (t) =>
    console.log(t.status, t.step ?? "", t.destination_transaction?.hash ?? ""),
});
console.log(done.status, done.reason ?? "");
