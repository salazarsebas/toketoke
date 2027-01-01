// Takes back a deposit to a vault that was never swept, with your own key and without
// toketoke: Ethereum, Solana and Starknet. The coins are at an address that only your
// refund address can empty, and nobody has to agree.
//
//   DEPLOYMENT=testnet.json bun take-back-vault.ts <way-back.json> [--key <file> --rpc <url>]
//
// way-back.json is what deposit.ts prints: {"asset":"eth","address":"0x...","inner":"..."}.
// DEPLOYMENT is the deployment file from the documentation, never from the API. Without
// --key nothing is signed: the call for the wallet of the refund address is printed. The
// key file holds the private key of that address, in hex, or for Solana as solana-keygen
// writes it. It is never read from the command line.
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { ed25519 } from "@noble/curves/ed25519.js";
import {
  parseAddress,
  type PinnedRoute,
  type RefundCall,
  refundCall,
} from "toketoke";

/** What you have to keep of a deposit, besides the key. */
export interface WayBack {
  asset: string;
  /** Your refund address, on the network of the vault. */
  address: string;
  /** Hex, from the deposit instructions. */
  inner: string;
}

const hex = (bytes: Uint8Array) => Buffer.from(bytes).toString("hex");

export async function wayBack(
  route: PinnedRoute,
  { address, inner }: WayBack,
): Promise<RefundCall> {
  const refund = hex(await parseAddress(route.chain, address));
  return refundCall(route, { inner, refund });
}

/** The 32 bytes of the private key in a file. Of a Solana keypair these are the first 32. */
export function readKey(text: string): Uint8Array {
  const trimmed = text.trim();
  const key = trimmed.startsWith("[")
    ? Uint8Array.from((JSON.parse(trimmed) as number[]).slice(0, 32))
    : Buffer.from(trimmed.replace(/^0x/, "").padStart(64, "0"), "hex");
  if (key.length !== 32) throw new Error("the key file holds no private key");
  return key;
}

/** Signs and sends the call. Returns the transaction's id. */
export async function send(
  call: RefundCall,
  from: string,
  key: Uint8Array,
  rpc: string,
): Promise<string> {
  if ("programId" in call) return solana(call, from, key, rpc);
  if ("to" in call) {
    const { createWalletClient, http, publicActions } = await import("viem");
    const { privateKeyToAccount } = await import("viem/accounts");
    const account = privateKeyToAccount(`0x${hex(key)}`);
    if (BigInt(account.address) !== BigInt(from))
      throw new Error(`this key is of ${account.address}, not of ${from}`);
    const wallet = createWalletClient({ account, transport: http(rpc) }).extend(
      publicActions,
    );
    const sent = await wallet.sendTransaction({
      chain: null,
      to: call.to as `0x${string}`,
      data: call.data as `0x${string}`,
    });
    const receipt = await wallet.waitForTransactionReceipt({ hash: sent });
    if (receipt.status !== "success")
      throw new Error(`transaction ${sent} failed`);
    return sent;
  }
  const { Account, RpcProvider } = await import("starknet");
  const provider = new RpcProvider({ nodeUrl: rpc });
  const account = new Account({
    provider,
    address: from,
    signer: `0x${hex(key)}`,
    cairoVersion: "1",
  });
  const { transaction_hash } = await account.execute(call);
  const receipt = await provider.waitForTransaction(transaction_hash);
  if (!receipt.isSuccess())
    throw new Error(`transaction ${transaction_hash} failed`);
  return transaction_hash;
}

/** One instruction, which the refund address pays and signs. */
async function solana(
  call: Extract<RefundCall, { programId: string }>,
  from: string,
  seed: Uint8Array,
  rpc: string,
): Promise<string> {
  const { base58 } = await import("@scure/base");
  if (base58.encode(ed25519.getPublicKey(seed)) !== from)
    throw new Error(`this key is not the one of ${from}`);
  const ask = async <T>(method: string, params: unknown[]): Promise<T> => {
    const response = await fetch(rpc, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    });
    const answer = (await response.json()) as {
      result?: T;
      error?: { message: string };
    };
    if (answer.result === undefined)
      throw new Error(`${method}: ${answer.error?.message ?? response.status}`);
    return answer.result;
  };
  const { value } = await ask<{ value: { blockhash: string } }>(
    "getLatestBlockhash",
    [{ commitment: "finalized" }],
  );
  // Signers first, then what changes, then what is only read, which ends with the program.
  const accounts = [...call.keys].sort(
    (a, b) =>
      Number(b.isSigner) - Number(a.isSigner) ||
      Number(b.isWritable) - Number(a.isWritable),
  );
  const names = [...accounts.map((a) => a.pubkey), call.programId];
  const data = Buffer.from(call.data, "base64");
  const message = Buffer.concat([
    Buffer.from([1, 0, 1 + accounts.filter((a) => !a.isWritable).length]),
    Buffer.from([names.length]),
    ...names.map((name) => base58.decode(name)),
    base58.decode(value.blockhash),
    Buffer.from([1, names.length - 1, call.keys.length]),
    Buffer.from(call.keys.map((k) => names.indexOf(k.pubkey))),
    Buffer.from([data.length]),
    data,
  ]);
  const transaction = Buffer.concat([
    Buffer.from([1]),
    ed25519.sign(message, seed),
    message,
  ]);
  const signature = await ask<string>("sendTransaction", [
    transaction.toString("base64"),
    // A deposit or an account that a block has only just taken counts already.
    { encoding: "base64", preflightCommitment: "confirmed" },
  ]);
  // It is sent, and a public node that is asked too often refuses for a while.
  for (let tries = 0; tries < 45; tries++) {
    await new Promise((resolve) => setTimeout(resolve, 2000));
    const statuses = await ask<{
      value: ({ err: unknown; confirmationStatus: string } | null)[];
    }>("getSignatureStatuses", [[signature]]).catch(() => undefined);
    const status = statuses?.value[0];
    if (status?.err) throw new Error(`transaction ${signature} failed`);
    if (status?.confirmationStatus === "finalized") return signature;
  }
  throw new Error(`transaction ${signature} is not seen in a block yet`);
}

if (import.meta.main) {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { key: { type: "string" }, rpc: { type: "string" } },
  });
  const file = process.env["DEPLOYMENT"];
  if (!file || !positionals[0])
    throw new Error(
      "usage: DEPLOYMENT=file bun take-back-vault.ts <way-back.json> [--key <file> --rpc <url>]",
    );
  const back = JSON.parse(readFileSync(positionals[0], "utf8")) as WayBack;
  const { routes } = JSON.parse(readFileSync(file, "utf8")) as {
    routes: PinnedRoute[];
  };
  const route = routes.find((r) => r.asset === back.asset);
  if (!route) throw new Error(`the deployment has no route for ${back.asset}`);
  const call = await wayBack(route, back);
  console.log(`From ${back.address}, on ${route.chain}:`);
  console.log(JSON.stringify(call, null, 2));
  if (values.key) {
    if (!values.rpc) throw new Error("name a node of the network with --rpc");
    const key = readKey(readFileSync(values.key, "utf8"));
    console.log(`sent: ${await send(call, back.address, key, values.rpc)}`);
  }
}
