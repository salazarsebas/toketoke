/** The calls to our two contracts, encoded. Whoever sends them needs a wallet and nothing else from here. */
import { createHash } from "node:crypto";

import { bytes, flag, list, number } from "./cxs.ts";

export type Call = {
  contract: "client" | "bridge";
  method: string;
  /** Eight bytes, hex. */
  entrypoint: string;
  /** Hex. */
  calldata: string;
};

/** The most that one piece of a transaction set or of results may have. See the README for what was measured. */
export const PIECE = 40_000;

const INTERFACE = { client: "Stellar::0.1", bridge: "Bridge::0.1" };

function call(
  contract: Call["contract"],
  method: string,
  ...args: Uint8Array[]
): Call {
  const entrypoint = createHash("sha256")
    .update(`${INTERFACE[contract]}::${method}`)
    .digest("hex")
    .slice(0, 16);
  return {
    contract,
    method,
    entrypoint: `0x${entrypoint}`,
    calldata: `0x${Buffer.concat(args).toString("hex")}`,
  };
}

/** What makes the client know ledger `sequence`. `set` is empty where the validators dropped it. */
export function bringLedger(
  sequence: number,
  header: Uint8Array,
  statements: Uint8Array[],
  set: Uint8Array,
  piece = PIECE,
): Call[] {
  // The first call carries the header and the statements too.
  const first =
    piece - header.length - statements.reduce((n, s) => n + s.length, 0);
  if (first <= 0) throw new Error("the header does not fit into a call");
  const calls = [
    call(
      "client",
      "submit",
      bytes(header),
      list(statements),
      bytes(set.subarray(0, first)),
      flag(set.length <= first),
    ),
  ];
  for (let at = first; at < set.length; at += piece)
    calls.push(
      call(
        "client",
        "resume",
        number(sequence),
        number(at),
        bytes(set.subarray(at, at + piece)),
        flag(at + piece >= set.length),
      ),
    );
  return calls;
}

export type Proof = {
  sequence: number;
  transaction: Uint8Array;
  results: Uint8Array;
  /** Where the results may be cut, ascending, with their length at the end. */
  cuts: number[];
  outcome: Uint8Array;
  /** Which of the transaction's events are locks. */
  indexes: number[];
};

/** What pays the locks of one transaction, once the client knows its ledger. */
export function mint(proof: Proof, piece = PIECE): Call[] {
  const { sequence, transaction, results, cuts, outcome, indexes } = proof;
  if (results.length + outcome.length <= piece)
    return indexes.map((index) =>
      call(
        "bridge",
        "mint",
        number(sequence),
        transaction,
        bytes(results),
        bytes(outcome),
        number(index),
      ),
    );
  const calls: Call[] = [];
  let at = 0;
  while (at < results.length) {
    const end = cuts.findLast((cut) => cut <= at + piece);
    if (end === undefined || end <= at)
      throw new Error("one result does not fit into a call");
    const part = bytes(results.subarray(at, end));
    const last = flag(end === results.length);
    calls.push(
      at === 0
        ? call("bridge", "begin", number(sequence), transaction, part, last)
        : call("bridge", "resume", number(sequence), number(at), part, last),
    );
    at = end;
  }
  for (const index of indexes)
    calls.push(call("bridge", "mint_resumed", bytes(outcome), number(index)));
  return calls;
}
