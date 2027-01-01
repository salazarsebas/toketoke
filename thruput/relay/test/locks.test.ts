import { afterAll, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { StrKey, xdr } from "@stellar/stellar-sdk";
import { serve } from "bun";

import { build } from "../../builder/src/build.ts";
import { Locks } from "../src/locks.ts";

const folder = mkdtempSync(join(tmpdir(), "relay-"));
const ESCROW = StrKey.encodeContract(Buffer.alloc(32, 0xe5));
const HASH = "ab".repeat(32);
const ID = "01".repeat(32);
const LEDGER = 1000;
const at = (ledger: number) => `${BigInt(ledger) << 32n}-0`;

/** An RPC of Stellar with one lock, which can forget. */
let oldest = 1;
let remembers = true;
let latest = 1010;
let asked: string[] = [];
const result = (method: string, params: { cursor?: string }) => {
  if (method === "getHealth")
    return { status: "healthy", latestLedger: latest, oldestLedger: oldest };
  if (method === "getTransaction")
    return remembers
      ? { status: "SUCCESS", ledger: LEDGER, resultMetaXdr: META }
      : { status: "NOT_FOUND" };
  const from = params.cursor ? BigInt(params.cursor.split("-")[0]!) >> 32n : 0n;
  const events =
    from >= LEDGER || oldest > LEDGER
      ? []
      : [
          {
            type: "contract",
            ledger: LEDGER,
            ledgerClosedAt: "2026-12-31T00:00:00Z",
            contractId: ESCROW,
            id: at(LEDGER),
            operationIndex: 0,
            transactionIndex: 1,
            txHash: HASH,
            inSuccessfulContractCall: true,
            topic: [xdr.ScVal.scvSymbol("locked").toXdr("base64")],
            value: LOCK.toXdr("base64"),
          },
        ];
  return { events, cursor: at(latest), latestLedger: latest };
};
const server = serve({
  port: 0,
  async fetch(request) {
    const { id, method, params } = (await request.json()) as {
      id: number;
      method: string;
      params: { cursor?: string };
    };
    asked.push(method);
    return Response.json({
      jsonrpc: "2.0",
      id,
      result: result(method, params),
    });
  },
});
const network = {
  passphrase: "",
  rpc: `http://127.0.0.1:${server.port}`,
  archive: "",
};
const LOCK = xdr.ScVal.scvMap([
  new xdr.ScMapEntry({
    key: xdr.ScVal.scvSymbol("id"),
    val: xdr.ScVal.scvBytes(Buffer.from(ID, "hex")),
  }),
]);
/** What the transaction returned. That there is no lock in it does not matter to who keeps it. */
const META = xdr.TransactionMeta.v4(
  new xdr.TransactionMetaV4({
    ext: xdr.ExtensionPoint.v0(),
    txChangesBefore: [],
    operations: [
      new xdr.OperationMetaV2({
        ext: xdr.ExtensionPoint.v0(),
        changes: [],
        events: [],
      }),
    ],
    txChangesAfter: [],
    sorobanMeta: new xdr.SorobanTransactionMetaV2({
      ext: xdr.SorobanTransactionMetaExt.v0(),
      returnValue: xdr.ScVal.scvU32(7),
    }),
    events: [],
    diagnosticEvents: [],
  }),
).toXdr("base64");

afterAll(async () => {
  await server.stop(true);
  rmSync(folder, { recursive: true });
});
beforeEach(() => {
  [oldest, remembers, latest, asked] = [1, true, 1010, []];
});

const quiet = () => {};
const failure = (work: Promise<unknown>) =>
  work.then(
    () => "it worked",
    (error: Error) => error.message,
  );
const unpaid = () => Promise.resolve(false);

test("a lock outlives the memory of the RPC and a restart", async () => {
  const file = join(folder, "outlives");
  const first = new Locks(network, ESCROW, file, quiet);
  expect(await first.look(unpaid)).toBe(1010);
  expect([...first.waiting.keys()]).toEqual([HASH]);

  [oldest, latest, remembers] = [1005, 2000, false];
  const second = new Locks(network, ESCROW, file, quiet);
  await second.look(unpaid);
  const seen = second.waiting.get(HASH)!;
  expect(seen.sequence).toBe(LEDGER);
  expect(seen.ids).toEqual([ID]);
  expect(seen.outcome.toString("hex")).toBe("000000030000000700000000");

  // The builder has all it needs, and does not ask for the transaction again.
  asked = [];
  const wanted = { escrow: ESCROW, quorum: 2 };
  expect(await failure(build(network, HASH, wanted, seen))).toContain(
    "locked nothing",
  );
  expect(await failure(build(network, HASH, wanted))).toContain("NOT_FOUND");
  expect(asked).toEqual(["getTransaction"]);

  second.done(HASH);
  expect(new Locks(network, ESCROW, file, quiet).waiting.size).toBe(0);
});

test("a lock whose transaction could not be read is looked for again", async () => {
  const file = join(folder, "again");
  const locks = new Locks(network, ESCROW, file, quiet);
  remembers = false;
  expect(await failure(locks.look(unpaid))).toContain("NOT_FOUND");
  remembers = true;
  await new Locks(network, ESCROW, file, quiet).look(unpaid);
  await locks.look(unpaid);
  await locks.look(unpaid);
  expect(locks.waiting.get(HASH)!.ids).toEqual([ID]);
});

test("what was paid is not kept, and a gap is said", async () => {
  const file = join(folder, "gap");
  const said: string[] = [];
  const locks = new Locks(network, ESCROW, file, (line) => said.push(line));
  await locks.look(() => Promise.resolve(true));
  expect(locks.waiting.size).toBe(0);
  [oldest, latest] = [5000, 9000];
  await locks.look(unpaid);
  expect(said).toHaveLength(1);
  expect(said[0]).toContain("has forgotten");
  // Only the lock of the escrow it was made for.
  const other = StrKey.encodeContract(Buffer.alloc(32, 1));
  expect(() => new Locks(network, other, file)).toThrow("another escrow");
});
