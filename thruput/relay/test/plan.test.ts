import { expect, test } from "bun:test";

import type { Call } from "../../builder/src/calls.ts";
import type { Lock } from "../../builder/src/stellar.ts";
import { type Known, plan } from "../src/plan.ts";

const lock = (id: string, units: number): Lock => ({
  index: 0,
  id,
  recipient: "",
  units: String(units),
});
const call = (
  contract: Call["contract"],
  method: string,
  calldata = "",
): Call => ({ contract, method, entrypoint: "", calldata, stores: "lock" });

const locks = [lock("a", 500), lock("b", 20)];
const calls = [
  call("client", "submit"),
  call("client", "resume"),
  call("bridge", "begin"),
  call("bridge", "mint_resumed", "a"),
  call("bridge", "mint_resumed", "b"),
];
const all: Known = { ledger: false, paid: new Set(), available: 1000n };
const names = (known: Partial<Known>) =>
  plan(locks, calls, { ...all, ...known }).send.map(
    (c) => c.method + c.calldata,
  );

test("everything is sent for locks that nobody proved yet", () => {
  expect(plan(locks, calls, all)).toEqual({ send: calls, later: [] });
});

test("a lock that was paid is not proven again", () => {
  expect(names({ paid: new Set(["a"]) })).toEqual([
    "submit",
    "resume",
    "begin",
    "mint_resumedb",
  ]);
});

test("a ledger that the client has is not brought again, results are", () => {
  expect(names({ ledger: true })).toEqual([
    "begin",
    "mint_resumeda",
    "mint_resumedb",
  ]);
});

test("a lock that does not fit now waits, and holds up no smaller one", () => {
  const { send, later } = plan(locks, calls, { ...all, available: 499n });
  expect(later).toEqual([locks[0]!]);
  expect(send).toEqual([...calls.slice(0, 3), calls[4]!]);
});

test("what one lock takes is not there for the next", () => {
  expect(plan(locks, calls, { ...all, available: 519n }).later).toEqual([
    locks[1]!,
  ]);
  expect(plan(locks, calls, { ...all, available: 520n }).later).toEqual([]);
});

test("nothing is sent when there is nothing to pay", () => {
  expect(names({ paid: new Set(["a", "b"]) })).toEqual([]);
  expect(names({ available: 0n })).toEqual([]);
});

test("calls of another transaction are refused", () => {
  expect(() => plan(locks.slice(1), calls, all)).toThrow("one mint");
});
