import { afterEach, expect, setSystemTime, test } from "bun:test";

import { Account, Keypair, Operation, rpc } from "@stellar/stellar-sdk";

import { Chain } from "../src/stellar.ts";

const { SUCCESS, FAILED, NOT_FOUND } = rpc.Api.GetTransactionStatus;

afterEach(() => void setSystemTime());

/** A node that says about a transaction what `answer` makes of how often it was sent and asked for. */
function node(
  answer: (sent: number, asked: number) => { status: string; late?: boolean },
  reply = "PENDING",
) {
  const seen = { made: 0, sent: [] as string[], asked: 0 };
  const chain = new Chain(
    { rpcUrl: "http://127.0.0.1:1", passphrase: "none", friendbotUrl: "" },
    1,
  );
  const key = Keypair.random();
  // The ledger's time stands still unless an answer is late, so moving our clock leaves the node behind.
  const ledger = Math.floor(Date.now() / 1000);
  Object.assign(chain.server, {
    getAccount: () =>
      Promise.resolve(new Account(key.publicKey(), String(++seen.made))),
    sendTransaction: (tx: { hash(): Uint8Array }) => {
      const hash = Buffer.from(tx.hash()).toString("hex");
      seen.sent.push(hash);
      return Promise.resolve({
        status: reply,
        hash,
        errorResult: { result: { type: "txBadSeq" } },
      });
    },
    getTransaction: () => {
      const { status, late } = answer(seen.sent.length, ++seen.asked);
      return Promise.resolve({
        status,
        latestLedgerCloseTime: String(late ? ledger + 1000 : ledger),
      });
    },
  });
  const send = () =>
    chain.send("a step", Operation.bumpSequence({ bumpTo: "0" }), [key]);
  return { seen, send };
}

test("a transaction that the node dropped is sent again as it was", async () => {
  const { seen, send } = node((sent) => ({
    status: sent < 3 ? NOT_FOUND : SUCCESS,
  }));
  const hash = await send();
  expect(seen.sent).toEqual([hash, hash, hash]);
  expect(seen.made).toBe(1);
});

test("a transaction whose time ran out is made again", async () => {
  const { seen, send } = node((sent) => ({
    status: sent < 2 ? NOT_FOUND : SUCCESS,
    late: sent < 2,
  }));
  const hash = await send();
  expect(seen.made).toBe(2);
  expect(seen.sent[1]).toBe(hash);
  expect(seen.sent[0]).not.toBe(hash);
});

test("it is not made again for ever", async () => {
  const { seen, send } = node(() => ({ status: NOT_FOUND, late: true }));
  expect(await send().catch(String)).toContain("a step: NOT_FOUND");
  expect(seen.made).toBe(3);
});

test("a transaction that failed is neither sent nor made again", async () => {
  const { seen, send } = node(() => ({ status: FAILED }));
  expect(await send().catch(String)).toContain("a step: FAILED");
  expect([seen.made, seen.sent.length]).toEqual([1, 1]);
});

test("our clock alone does not say that a transaction is dead", async () => {
  const { seen, send } = node(() => {
    setSystemTime(Date.now() + 200_000);
    return { status: NOT_FOUND };
  });
  const error = await send().catch(String);
  expect(error).toContain(`a step: the outcome of ${seen.sent[0]} is unknown`);
  expect([seen.made, seen.sent.length]).toEqual([1, 1]);
});

test("an error for a transaction that was applied is a success", async () => {
  const { seen, send } = node(
    (_, asked) => ({ status: asked < 3 ? NOT_FOUND : SUCCESS }),
    "ERROR",
  );
  const hash = await send();
  expect(seen.sent).toEqual([hash]);
  expect(seen.made).toBe(1);
});

test("an error for a transaction that failed in a ledger says so", async () => {
  const { seen, send } = node(() => ({ status: FAILED }), "ERROR");
  expect(await send().catch(String)).toContain("a step: FAILED");
  expect([seen.made, seen.sent.length]).toEqual([1, 1]);
});

test("an error for a transaction that nobody knows is thrown", async () => {
  const { seen, send } = node(() => ({ status: NOT_FOUND }), "ERROR");
  expect(await send().catch(String)).toContain("a step: txBadSeq");
  expect([seen.made, seen.sent.length]).toEqual([1, 1]);
});
