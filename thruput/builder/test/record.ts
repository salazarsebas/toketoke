/**
 * bun test/record.ts LEDGER
 *
 * Writes the fixtures: one ledger of testnet with a transaction that made events, and of the same archive file the
 * ledger before the largest transaction set and the largest results. The tests in Rust read them too.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

import { xdr } from "@stellar/stellar-sdk";

import { readParts } from "../src/build.ts";
import {
  checkpoint,
  findResults,
  findSet,
  readArchive,
  readTransaction,
  TESTNET,
} from "../src/stellar.ts";

const folder = resolve(import.meta.dir, "../../fixtures");
const last = checkpoint(Number(process.argv[2]));
const write = (name: string, bytes: Uint8Array) => {
  mkdirSync(join(folder, name, ".."), { recursive: true });
  writeFileSync(join(folder, name), bytes);
};

async function record(name: string, sequence: number) {
  const parts = await readParts(TESTNET, sequence);
  write(`${name}/header.xdr`, parts.header);
  write(`${name}/set.xdr`, parts.set);
  write(`${name}/results.xdr`, parts.results);
  const keys = [...parts.statements.keys()].sort();
  for (const [i, key] of keys.entries())
    write(`${name}/statement-${i}.xdr`, parts.statements.get(key)!);
  console.log(name, sequence, keys, parts.set.length, parts.results.length);
}

const sets = await readArchive(TESTNET, "transactions", last);
const results = await readArchive(TESTNET, "results", last);
const all = Array.from({ length: 62 }, (_, i) => last - 62 + i);
const size = (n: number) => findSet(sets, n + 1).length;
await record("large", all.toSorted((a, b) => size(b) - size(a))[0]!);

// A small ledger, with a contract call that announced something more than once.
for (const n of all.toSorted((a, b) => size(a) - size(b))) {
  let found;
  try {
    found = xdr.TransactionResultSet.fromXDR(findResults(results, n).results);
  } catch {
    continue;
  }
  for (const { transactionHash } of found.results) {
    const hash = Buffer.from(transactionHash.toXDR()).toString("hex");
    const read = await readTransaction(TESTNET, hash).catch(() => undefined);
    if (!read) continue;
    const { events } = xdr.InvokeHostFunctionSuccessPreImage.fromXDR(
      read.outcome,
    );
    if (events.length < 2) continue;
    await record("real", n);
    write("real/transaction", Buffer.from(hash, "hex"));
    write("real/outcome.xdr", read.outcome);
    console.log(hash, events.length, "events", read.outcome.length);
    process.exit(0);
  }
}
throw new Error("no such transaction in this file");
