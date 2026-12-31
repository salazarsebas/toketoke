import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { secp256k1 } from "@noble/curves/secp256k1.js";
import { ripemd160 } from "@noble/hashes/legacy.js";
import { depositAddress, outputScript, segwitAddress } from "toketoke";

import { BRIDGE, USER, VAULT } from "../packages/sdk/test/fixtures.ts";
import { readKey, refundTerms, takeBack } from "./take-back.ts";

const sha256 = (b: Uint8Array) => createHash("sha256").update(b).digest();
const hash256 = (b: Uint8Array) => sha256(sha256(b));

// Keys made from public strings: they protect nothing.
const secret = Uint8Array.from(sha256(Buffer.from("toketoke take back")));
const publicKey = Buffer.from(secp256k1.getPublicKey(secret, true));
const back = segwitAddress(0, ripemd160(sha256(publicKey)));
const wif = encodeWif(secret);

const { witnessScript, address } = await depositAddress(
  { bridge: BRIDGE, recipient: USER, refundAddress: back, salt: 7 },
  VAULT,
);
const coin = { txid: "1f".repeat(32), vout: 1, sats: 1_000_000n };
const terms = {
  witnessScript,
  secret,
  coin,
  to: back,
  fee: 1_000n,
  network: "signet" as const,
};

function encodeWif(key: Uint8Array): string {
  const payload = Buffer.from([0xef, ...key, 1]);
  const all = Buffer.concat([payload, hash256(payload).subarray(0, 4)]);
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  let out = "";
  for (let n = BigInt(`0x${all.toString("hex")}`); n > 0n; n /= 58n)
    out = letters[Number(n % 58n)] + out;
  return out;
}

test("the transaction spends the ELSE branch with a valid signature", () => {
  const raw = Buffer.from(takeBack(terms), "hex");
  let at = 0;
  const take = (n: number) => raw.subarray(at, (at += n));
  const length = () => {
    const first = take(1)[0]!;
    return first < 0xfd ? first : take(2).readUInt16LE();
  };
  expect(take(4).readUInt32LE()).toBe(2);
  expect([...take(3)]).toEqual([0, 1, 1]);
  const outpoint = take(36);
  expect(take(1)[0]).toBe(0);
  const sequence = take(4);
  expect(sequence.readUInt32LE()).toBe(4320);
  expect(take(1)[0]).toBe(1);
  const output = raw.subarray(at, at + 8 + 1 + 22);
  expect(take(8).readBigUInt64LE()).toBe(999_000n);
  expect(take(length())).toEqual(Buffer.from(outputScript(back)));
  expect(take(1)[0]).toBe(4);
  const [signature, key, branch, script] = [0, 1, 2, 3].map(() =>
    take(length()),
  );
  expect(key).toEqual(publicKey);
  expect(branch!.length).toBe(0);
  expect(script!.toString("hex")).toBe(witnessScript);
  expect(take(4).readUInt32LE()).toBe(0);
  expect(at).toBe(raw.length);

  // BIP 143, written out here again so that the two have to agree.
  const amount = Buffer.alloc(8);
  amount.writeBigUInt64LE(coin.sats);
  const size = Buffer.from([0xfd, script!.length & 0xff, script!.length >> 8]);
  const digest = hash256(
    Buffer.concat([
      Buffer.from([2, 0, 0, 0]),
      hash256(outpoint),
      hash256(sequence),
      outpoint,
      size,
      script!,
      amount,
      sequence,
      hash256(output),
      Buffer.from([0, 0, 0, 0, 1, 0, 0, 0]),
    ]),
  );
  expect(signature!.at(-1)).toBe(1);
  expect(
    secp256k1.verify(signature!.subarray(0, -1), digest, publicKey, {
      prehash: false,
      format: "der",
    }),
  ).toBe(true);
});

test("what it refuses", () => {
  const other = Uint8Array.from(sha256(Buffer.from("somebody else")));
  expect(() => takeBack({ ...terms, secret: other })).toThrow("return address");
  expect(() => takeBack({ ...terms, fee: 50_001n })).toThrow("fee");
  expect(() => takeBack({ ...terms, coin: { ...coin, sats: 1_500n } })).toThrow(
    "below 546",
  );
  expect(() => refundTerms("63ab")).toThrow("not the witness script");
  expect(() => readKey("no key here")).toThrow("No private key");
  expect(readKey(`Private key: ${wif}`)).toEqual(secret);
});

test("from the two files, and nothing is sent unless asked", async () => {
  const dir = mkdtempSync(join(tmpdir(), "take-back-"));
  const recovery = join(dir, "recovery.txt");
  const keys = join(dir, "key.txt");
  writeFileSync(
    recovery,
    `Deposit address: ${address}\nReturn address:  ${back}\nWitness script:  ${witnessScript}\n`,
  );
  writeFileSync(keys, `Private key: ${wif}\n`);
  const sent: string[] = [];
  const explorer = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      if (request.method === "POST") {
        sent.push(await request.text());
        return new Response("ab".repeat(32));
      }
      const status = { confirmed: true, block_height: 1000 };
      return Response.json([
        { txid: coin.txid, vout: 1, value: 1_000_000, status },
      ]);
    },
  });
  const run = async (...extra: string[]) => {
    const child = Bun.spawn(
      [
        "bun",
        join(import.meta.dir, "take-back.ts"),
        recovery,
        "--key",
        keys,
        ...extra,
      ],
      { env: { ...process.env, BITCOIN_API: explorer.url.origin } },
    );
    return new Response(child.stdout).text();
  };
  const out = await run();
  expect(out).toContain("in block 5320 or later");
  expect(out).toContain(takeBack(terms));
  expect(sent).toEqual([]);
  expect(await run("--send")).toContain("Sent: abab");
  expect(sent).toEqual([takeBack(terms)]);
  await explorer.stop(true);
  rmSync(dir, { recursive: true });
}, 30_000);
