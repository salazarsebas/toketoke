/** The inclusion proof the light client takes, built from a regtest node. */
import { createHash } from "node:crypto";

import type { bitcoind } from "../../../tools/deploy/src/bitcoin.ts";

const sha256 = (b: Uint8Array) => createHash("sha256").update(b).digest();
const hash256 = (b: Uint8Array) => sha256(sha256(b));

/** A transaction without its witnesses, the form its id is the hash of. */
export function stripped(raw: Buffer): Buffer {
  if (raw[4] !== 0) return raw;
  let at = 6;
  const number = () => {
    const first = raw[at++]!;
    if (first < 0xfd) return first;
    const size = first === 0xfd ? 2 : 4;
    const value = raw.readUIntLE(at, size);
    at += size;
    return value;
  };
  const skip = (n: number) => (at += n);
  const inputs = number();
  for (let i = 0; i < inputs; i++) {
    skip(36);
    skip(number() + 4);
  }
  const outputs = number();
  for (let i = 0; i < outputs; i++) {
    skip(8);
    skip(number());
  }
  return Buffer.concat([
    raw.subarray(0, 4),
    raw.subarray(6, at),
    raw.subarray(raw.length - 4),
  ]);
}

/** Siblings are hashed once: the contract hashes them the second time. */
export async function inclusion(
  node: ReturnType<typeof bitcoind>,
  txid: string,
) {
  const found = await node.call<{ blockhash: string }>("getrawtransaction", [
    txid,
    true,
  ]);
  const block = await node.call<{
    height: number;
    tx: { txid: string; hex: string }[];
  }>("getblock", [found.blockhash, 2]);
  const position = block.tx.findIndex((t) => t.txid === txid);
  let preimages = block.tx.map((t) => stripped(Buffer.from(t.hex, "hex")));
  const rawTx = preimages[position]!;
  const siblings: Buffer[] = [];
  for (let index = position; preimages.length > 1; index >>= 1) {
    siblings.push(sha256(preimages[index ^ 1] ?? preimages[index]!));
    const hashes = preimages.map(hash256);
    preimages = hashes
      .filter((_, i) => i % 2 === 0)
      .map((left, i) => Buffer.concat([left, hashes[2 * i + 1] ?? left]));
  }
  const header = await node.call<string>("getblockheader", [
    found.blockhash,
    false,
  ]);
  return {
    rawTx,
    proof: {
      height: block.height,
      header: Buffer.from(header, "hex"),
      index: position,
      siblings: Buffer.concat(siblings),
    },
  };
}
