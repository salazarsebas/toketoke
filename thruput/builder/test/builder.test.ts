import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";

import { Address, StrKey, xdr } from "@stellar/stellar-sdk";

import { choose } from "../src/build.ts";
import { bringLedger, mint, PIECE } from "../src/calls.ts";
import { bytes, number } from "../src/cxs.ts";
import {
  checkpoint,
  cuts,
  findLocks,
  findQuorum,
  records,
  sha256,
} from "../src/stellar.ts";

const folder = resolve(import.meta.dir, "../../fixtures");
const file = (name: string) => readFileSync(join(folder, name));

test("numbers have the shortest form", () => {
  const all: [number | bigint, string][] = [
    [0, "00"],
    [62, "3e"],
    [63, "3f3f"],
    [255, "3fff"],
    [256, "7f0001"],
    [65_535, "7fffff"],
    [65_536, "bf00000100"],
    [2n ** 32n - 1n, "bfffffffff"],
    [2n ** 32n, "ff0000000001000000"],
    [2n ** 64n - 1n, "ffffffffffffffffff"],
  ];
  for (const [value, hex] of all)
    expect(number(value).toString("hex")).toBe(hex);
  expect(() => number(-1)).toThrow();
  expect(() => number(2n ** 64n)).toThrow();
});

/** A test in Rust compares the same files with what the contract takes. */
test("results are cut where the contract can stop", () => {
  for (const name of ["real", "large"]) {
    const results = file(`${name}/results.xdr`);
    const places = JSON.parse(file(`${name}/cuts.json`).toString()) as number[];
    const found = cuts(xdr.TransactionResultSet.fromXDR(results));
    expect(found).toEqual(places);
    expect(found.at(-1)).toBe(results.length);
  }
});

test("a set is cut without losing a byte", () => {
  const header = file("large/header.xdr");
  const statements = [0, 1].map((i) => file(`large/statement-${i}.xdr`));
  const set = file("large/set.xdr");
  const calls = bringLedger(7, header, statements, set);
  expect(calls.map((call) => call.method)).toEqual([
    "submit",
    "resume",
    "resume",
  ]);
  // What comes before the piece in a later call: the ledger, where the piece begins, and its length.
  const first = PIECE - header.length - 640;
  const sent = Buffer.concat(
    calls.map((c) => Buffer.from(c.calldata.slice(2), "hex")),
  );
  expect(sent.length).toBeGreaterThan(set.length);
  const start = Buffer.concat([number(7), number(first)]);
  const second = Buffer.concat([
    start,
    bytes(set.subarray(first, first + PIECE)),
    Buffer.from([0]),
  ]);
  expect(calls[1]!.calldata).toBe(`0x${second.toString("hex")}`);
  const last = Buffer.concat([
    number(7),
    number(first + PIECE),
    bytes(set.subarray(first + PIECE)),
    Buffer.from([1]),
  ]);
  expect(calls[2]!.calldata).toBe(`0x${last.toString("hex")}`);
});

test("one call if all fits, pieces if not", () => {
  const results = file("real/results.xdr");
  const proof = {
    sequence: 7,
    transaction: file("real/transaction"),
    results,
    cuts: cuts(xdr.TransactionResultSet.fromXDR(results)),
    outcome: file("real/outcome.xdr"),
    indexes: [1, 3],
  };
  const methods = (piece?: number) => mint(proof, piece).map((c) => c.method);
  expect(methods()).toEqual(["mint", "mint"]);
  expect(methods(1000)).toEqual([
    "begin",
    "resume",
    "resume",
    "mint_resumed",
    "mint_resumed",
  ]);
  expect(() => mint(proof, 10)).toThrow("does not fit");
});

test("finds no lock where there is none", () => {
  const outcome = file("real/outcome.xdr");
  const { events } = xdr.InvokeHostFunctionSuccessPreImage.fromXDR(outcome);
  expect(events.length).toBe(2);
  const escrow = Address.contract(Buffer.alloc(32, 7)).toString();
  expect(findLocks(outcome, escrow)).toEqual([]);
  // The result has the hash of it, so the contract would take it for this transaction.
  expect(file("real/results.xdr").includes(sha256(outcome))).toBe(true);
});

test("takes as many statements as the client wants", () => {
  const all = new Map(["A", "B", "C"].map((k) => [k, Buffer.from(k)]));
  expect(choose(all, { quorum: 2 }).length).toBe(2);
  expect(choose(all, { quorum: 1, validators: ["C"] })).toEqual([
    Buffer.from("C"),
  ]);
  expect(() => choose(all, { quorum: 2, validators: ["C", "D"] })).toThrow(
    "1 statements",
  );
});

test("reads the files of an archive", () => {
  const record = (text: string) =>
    Buffer.concat([Buffer.from([0x80, 0, 0, text.length]), Buffer.from(text)]);
  const found = records(Buffer.concat([record("one"), record("three")]));
  expect(found.map(String)).toEqual(["one", "three"]);
  expect([0, 63, 64, 127].map(checkpoint)).toEqual([63, 63, 127, 127]);
});

test("the validators have to agree on whom they trust", () => {
  const word = (n: number) => Buffer.from([n >>> 24, n >>> 16, n >>> 8, n]);
  const set = (threshold: number, keys: number[], groups = 0) =>
    Buffer.concat([
      word(threshold),
      word(keys.length),
      ...keys.flatMap((key) => [word(0), Buffer.alloc(32, key)]),
      word(groups),
      // A group is a set again, here an empty one.
      ...Array.from({ length: groups }, () => Buffer.alloc(12)),
    ]);
  const record = (ledger: number, ...sets: Buffer[]) =>
    Buffer.concat([
      ...[0, sets.length].map(word),
      ...sets,
      ...[ledger, 0].map(word),
    ]);
  const key = (n: number) => StrKey.encodeEd25519PublicKey(Buffer.alloc(32, n));
  const two = { threshold: 2, validators: [key(1), key(2), key(3)].sort() };

  // The order is theirs, and another ledger is not asked about.
  const file = [
    record(6, set(1, [9])),
    record(7, set(2, [1, 2, 3]), set(2, [3, 1, 2])),
  ];
  expect(findQuorum(file, 7)).toEqual(two);
  expect(() => findQuorum(file, 8)).toThrow("0 different");
  const split = record(7, set(2, [1, 2, 3]), set(2, [1, 2, 4]));
  expect(() => findQuorum([split], 7)).toThrow("2 different");
  expect(() => findQuorum([record(7, set(1, [1], 1))], 7)).toThrow("groups");
});
