// Takes back a deposit that was never credited, with your own key and without toketoke.
//
//   bun take-back.ts <recovery file> --key <file with the key> [--to tb1q...]
//                    [--coin txid:vout:sats] [--fee sats] [--send]
//
// The recovery file is what the transfer page saves. The key file is the rescue key file,
// or any file that holds the private key (WIF) of the return address. The key is read from
// a file only, never from the command line, where it would stay in the shell's history.
// Without --coin the coin is looked up on mempool.space. Without --send nothing is sent:
// the signed transaction is only printed.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { secp256k1 } from "@noble/curves/secp256k1.js";
import { ripemd160 } from "@noble/hashes/legacy.js";
import { type BitcoinNetwork, outputScript, segwitAddress } from "toketoke";

/** Outputs below this are not relayed. */
const DUST = 546n;
/** More than this is a typing mistake, not a fee. */
const MAX_FEE = 50_000n;
const DEFAULT_FEE = 1_000n;
const BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const EXPLORER = "https://mempool.space/signet/api";

export interface Coin {
  txid: string;
  vout: number;
  sats: bigint;
}

export interface Refund {
  /** Hex, from the recovery file. */
  witnessScript: string;
  /** The private key of the return address, 32 bytes. */
  secret: Uint8Array;
  coin: Coin;
  /** Where the coins go. */
  to: string;
  fee: bigint;
  network: BitcoinNetwork;
}

const sha256 = (b: Uint8Array) => createHash("sha256").update(b).digest();
const hash256 = (b: Uint8Array) => sha256(sha256(b));
const le = (n: number | bigint, bytes: number) => {
  const out = Buffer.alloc(8);
  out.writeBigUInt64LE(BigInt(n));
  return out.subarray(0, bytes);
};
/** Bitcoin's length prefix. A witness script of this bridge is longer than one byte can say. */
const sized = (b: Uint8Array) =>
  Buffer.concat([
    b.length < 0xfd
      ? Buffer.from([b.length])
      : Buffer.concat([Buffer.from([0xfd]), le(b.length, 2)]),
    b,
  ]);

/** The script as its pushes (bytes) and other opcodes (numbers). */
function tokens(script: Uint8Array): (number | Buffer)[] {
  const out: (number | Buffer)[] = [];
  for (let at = 0; at < script.length;) {
    const op = script[at++]!;
    if (op > 75) out.push(op);
    else {
      out.push(Buffer.from(script.subarray(at, at + op)));
      at += op;
    }
  }
  return out;
}

/** What the refund branch of a deposit script asks for: a waiting time and one key. */
export function refundTerms(witnessScript: string): {
  refundAfter: number;
  keyHash: string;
} {
  const script = Buffer.from(witnessScript, "hex");
  const [number, csv, drop, dup, hash160, keyHash, verify, check, end] =
    tokens(script).slice(-9);
  const shape = [csv, drop, dup, hash160, verify, check, end];
  if (
    script.toString("hex") !== witnessScript.toLowerCase() ||
    shape.join() !== [0xb2, 0x75, 0x76, 0xa9, 0x88, 0xac, 0x68].join() ||
    !(keyHash instanceof Buffer) ||
    keyHash.length !== 20 ||
    number === undefined
  )
    throw new Error("This is not the witness script of a toketoke deposit.");
  const refundAfter =
    typeof number === "number"
      ? number - 0x50
      : number.reduce((sum, byte, i) => sum + byte * 256 ** i, 0);
  if (!(refundAfter > 0 && refundAfter <= 0xffff))
    throw new Error(
      "The waiting time in this script is not a number of blocks.",
    );
  return { refundAfter, keyHash: keyHash.toString("hex") };
}

/** The signed transaction, hex, that spends a deposit through its refund branch. */
export function takeBack(refund: Refund): string {
  const { coin, fee, secret } = refund;
  const script = Buffer.from(refund.witnessScript, "hex");
  const { refundAfter, keyHash } = refundTerms(refund.witnessScript);
  const publicKey = Buffer.from(secp256k1.getPublicKey(secret, true));
  if (Buffer.from(ripemd160(sha256(publicKey))).toString("hex") !== keyHash)
    throw new Error("This key is not the one of the deposit's return address.");
  if (fee <= 0n || fee > MAX_FEE)
    throw new Error(`The fee has to be between 1 and ${MAX_FEE} satoshis.`);
  if (coin.sats - fee < DUST)
    throw new Error(`What is left after the fee is below ${DUST} satoshis.`);
  if (!/^[0-9a-f]{64}$/.test(coin.txid))
    throw new Error("The transaction id is not 64 hex characters.");

  const outpoint = Buffer.concat([
    Buffer.from(coin.txid, "hex").reverse(),
    le(coin.vout, 4),
  ]);
  const sequence = le(refundAfter, 4);
  const output = Buffer.concat([
    le(coin.sats - fee, 8),
    sized(outputScript(refund.to, refund.network)),
  ]);
  // BIP 143, for the one input and the one output.
  const digest = hash256(
    Buffer.concat([
      le(2, 4),
      hash256(outpoint),
      hash256(sequence),
      outpoint,
      sized(script),
      le(coin.sats, 8),
      sequence,
      hash256(output),
      le(0, 4),
      le(1, 4),
    ]),
  );
  const signature = secp256k1
    .sign(digest, secret, { prehash: false })
    .toBytes("der");
  // The empty item takes the ELSE branch of the script.
  const witness = [
    Buffer.concat([signature, Buffer.from([1])]),
    publicKey,
    Buffer.alloc(0),
    script,
  ];
  return Buffer.concat([
    le(2, 4),
    Buffer.from([0, 1, 1]),
    outpoint,
    Buffer.from([0]),
    sequence,
    Buffer.from([1]),
    output,
    Buffer.from([witness.length]),
    ...witness.map(sized),
    le(0, 4),
  ]).toString("hex");
}

/** A private key of a test network in the text of a file, as wallets export it (WIF). */
export function readKey(text: string): Uint8Array {
  for (const [wif] of text.matchAll(/\b[c][1-9A-HJ-NP-Za-km-z]{51}\b/g)) {
    let value = 0n;
    for (const letter of wif)
      value = value * 58n + BigInt(BASE58.indexOf(letter));
    const bytes = Buffer.from(value.toString(16).padStart(76, "0"), "hex");
    const payload = bytes.subarray(0, 34);
    if (
      bytes.length === 38 &&
      payload[0] === 0xef &&
      payload[33] === 1 &&
      hash256(payload).subarray(0, 4).equals(bytes.subarray(34))
    )
      return Uint8Array.from(payload.subarray(1, 33));
  }
  throw new Error("No private key of a test network in the key file.");
}

async function explorer(path: string, body?: string): Promise<string> {
  const base = process.env["BITCOIN_API"] ?? EXPLORER;
  const response = await fetch(
    `${base}${path}`,
    body ? { method: "POST", body } : {},
  );
  const text = await response.text();
  if (!response.ok)
    throw new Error(`${base} answered ${response.status}: ${text}`);
  return text;
}

async function main(): Promise<void> {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      key: { type: "string" },
      to: { type: "string" },
      coin: { type: "string" },
      fee: { type: "string" },
      send: { type: "boolean" },
    },
  });
  const [file] = positionals;
  if (!file || !values.key)
    throw new Error(
      "usage: bun take-back.ts <recovery file> --key <key file> [--to address] [--coin txid:vout:sats] [--fee sats] [--send]",
    );
  const text = readFileSync(file, "utf8");
  const field = (name: string) =>
    new RegExp(`^${name}:\\s*(\\S+)`, "m").exec(text)?.[1];
  const witnessScript = field("Witness script");
  const back = field("Return address");
  if (!witnessScript || !back)
    throw new Error("This is not a recovery details file.");
  const network: BitcoinNetwork = back.startsWith("bcrt1")
    ? "regtest"
    : "signet";
  const address = segwitAddress(
    0,
    sha256(Buffer.from(witnessScript, "hex")),
    network,
  );
  const written = field("Deposit address");
  if (written && written !== address)
    throw new Error(
      "The witness script does not belong to the deposit address.",
    );
  const { refundAfter } = refundTerms(witnessScript);

  let coin: Coin;
  let height: number | undefined;
  if (values.coin) {
    const [txid = "", vout = "", sats = ""] = values.coin.split(":");
    if (!/^\d+$/.test(vout) || !/^\d+$/.test(sats))
      throw new Error("--coin is txid:vout:sats");
    coin = { txid, vout: Number(vout), sats: BigInt(sats) };
  } else {
    if (network !== "signet")
      throw new Error("Give the coin with --coin txid:vout:sats.");
    const found = JSON.parse(await explorer(`/address/${address}/utxo`)) as {
      txid: string;
      vout: number;
      value: number;
      status: { confirmed: boolean; block_height?: number };
    }[];
    const [only, ...more] = found;
    if (!only) throw new Error(`No unspent coin at ${address}.`);
    if (more.length)
      throw new Error(
        `Several coins at ${address}. Take them one at a time:\n${found
          .map((c) => `  --coin ${c.txid}:${c.vout}:${c.value}`)
          .join("\n")}`,
      );
    coin = { txid: only.txid, vout: only.vout, sats: BigInt(only.value) };
    height = only.status.block_height;
  }

  const to = values.to ?? back;
  const fee = values.fee ? BigInt(values.fee) : DEFAULT_FEE;
  const raw = takeBack({
    witnessScript,
    secret: readKey(readFileSync(values.key, "utf8")),
    coin,
    to,
    fee,
    network,
  });
  console.log(`Deposit address: ${address}`);
  console.log(`Sends ${coin.sats - fee} satoshis to ${to}, fee ${fee}.`);
  console.log(
    height
      ? `Bitcoin accepts it in block ${height + refundAfter} or later.`
      : `Bitcoin accepts it ${refundAfter} blocks after the block of the deposit, or later.`,
  );
  console.log(`\n${raw}\n`);
  if (!values.send)
    return console.log("Nothing was sent. Add --send to send it.");
  console.log(`Sent: ${await explorer("/tx", raw)}`);
}

if (import.meta.main)
  main().catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  });
