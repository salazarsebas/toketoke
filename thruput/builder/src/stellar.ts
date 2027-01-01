/** Reads Stellar's public archive and an RPC. Nothing of it is believed by the contracts, so neither has to be honest. */
import { createHash } from "node:crypto";
import { gunzipSync } from "node:zlib";

import { Address, Keypair, StrKey, xdr } from "@stellar/stellar-sdk";

export type Network = {
  passphrase: string;
  rpc: string;
  archive: string;
};

export const TESTNET: Network = {
  passphrase: "Test SDF Network ; September 2015",
  rpc: "https://soroban-testnet.stellar.org",
  archive: "https://history.stellar.org/prd/core-testnet/core_testnet_001",
};

export const sha256 = (bytes: Uint8Array): Buffer =>
  createHash("sha256").update(bytes).digest();

type Encodes = { toXDR(): Uint8Array };
const encode = (value: Encodes): Buffer => Buffer.from(value.toXDR());

/** Archives have one file for every 64 ledgers. */
export const checkpoint = (sequence: number): number => sequence | 63;

export type Kind = "ledger" | "transactions" | "results" | "scp";

/** Where an archive has the file with ledger `sequence`. */
export function archiveUrl(
  archive: string,
  kind: Kind,
  sequence: number,
): string {
  const name = checkpoint(sequence).toString(16).padStart(8, "0");
  const folders = [name.slice(0, 2), name.slice(2, 4), name.slice(4, 6)];
  return `${archive}/${kind}/${folders.join("/")}/${kind}-${name}.xdr.gz`;
}

export async function readArchive(
  network: Network,
  kind: Kind,
  sequence: number,
): Promise<Buffer[]> {
  const url = archiveUrl(network.archive, kind, sequence);
  const response = await fetch(url);
  if (response.status === 404)
    throw new Error(
      `${url} is not there. An archive gets ledger ${sequence} only after ledger ${checkpoint(sequence)}, every five minutes or so`,
    );
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return unpack(await response.arrayBuffer());
}

/** The records of an archive file as it is served. */
export const unpack = (file: ArrayBuffer | Uint8Array): Buffer[] =>
  records(gunzipSync(file));

/** The records of an archive file. Each has its length before it, with the first bit set. */
export function records(file: Buffer): Buffer[] {
  const found = [];
  for (let at = 0; at < file.length;) {
    const length = file.readUInt32BE(at) & 0x7fffffff;
    found.push(file.subarray(at + 4, at + 4 + length));
    at += 4 + length;
  }
  return found;
}

/** The header of ledger `sequence`, exactly as it was hashed. */
export function findHeader(file: Buffer[], sequence: number): Buffer {
  for (const record of file) {
    const entry = xdr.LedgerHeaderHistoryEntry.fromXDR(record);
    if (entry.header.ledgerSeq === sequence) return encode(entry.header);
  }
  throw new Error(`the archive has no header of ledger ${sequence}`);
}

/** The transaction set of ledger `sequence`. Nothing if the validators dropped it. */
export function findSet(file: Buffer[], sequence: number): Buffer {
  for (const record of file) {
    const entry = xdr.TransactionHistoryEntry.fromXDR(record);
    if (entry.ledgerSeq !== sequence) continue;
    if (entry.ext.type !== "generalizedTxSet")
      throw new Error(`ledger ${sequence} has a set of the old kind`);
    return encode(entry.ext.generalizedTxSet);
  }
  return Buffer.alloc(0);
}

/** The results of ledger `sequence`, and where they may be cut. */
export function findResults(
  file: Buffer[],
  sequence: number,
): { results: Buffer; cuts: number[] } {
  for (const record of file) {
    const entry = xdr.TransactionHistoryResultEntry.fromXDR(record);
    if (entry.ledgerSeq === sequence)
      return {
        results: encode(entry.txResultSet),
        cuts: cuts(entry.txResultSet),
      };
  }
  throw new Error(`the archive has no results of ledger ${sequence}`);
}

/** The contract stops between transactions, between operations and between trades. */
export function cuts(set: xdr.TransactionResultSet): number[] {
  const found = [4];
  let at = 4;
  for (const pair of set.results) {
    const end = at + encode(pair).length;
    const outer = pair.result.result;
    const inner =
      "innerResultPair" in outer ? outer.innerResultPair.result.result : outer;
    const operations = "results" in inner ? inner.results : [];
    const lengths = operations.map((o) => encode(o as Encodes).length);
    // Before the operations come the hash, the fee and the code, for a fee bump twice, and then their number. After
    // them comes one empty extension for each.
    at = end - (inner === outer ? 4 : 8) - lengths.reduce((a, b) => a + b, 0);
    if (operations.length > 0) found.push(at);
    for (const [i, operation] of operations.entries()) {
      let trade = at + 16;
      const sizes = trades(operation);
      // Also before the first one.
      if (sizes) found.push(trade, ...sizes.map((size) => (trade += size)));
      at += lengths[i]!;
      found.push(at);
    }
    at = end;
    found.push(at);
  }
  return [...new Set(found)];
}

/** How many bytes each trade of an operation has, if it traded. */
function trades(operation: xdr.OperationResult): number[] | undefined {
  const bytes = encode(operation);
  const reader = (at: number) => bytes.readInt32BE(at);
  const trading = [2, 3, 4, 12, 13];
  if (reader(0) !== 0 || !trading.includes(reader(4)) || reader(8) !== 0)
    return undefined;
  const sizes = [];
  let at = 16;
  for (let left = reader(12); left > 0; left--) {
    const start = at;
    at += [4 + 32 + 8, 4 + 4 + 32 + 8, 4 + 32][reader(at)]!;
    for (let asset = 0; asset < 2; asset++)
      at += [4, 4 + 4 + 36, 4 + 12 + 36][reader(at)]! + 8;
    sizes.push(at - start);
  }
  return sizes;
}

/** One statement of each validator that decided ledger `sequence`, with a signature that is good. */
export function findStatements(
  file: Buffer[],
  sequence: number,
  network: Network,
): Map<string, Buffer> {
  const found = new Map<string, Buffer>();
  const prefix = Buffer.concat([
    sha256(Buffer.from(network.passphrase)),
    Buffer.from([0, 0, 0, 1]),
  ]);
  for (const record of file) {
    const entry = xdr.ScpHistoryEntry.fromXDR(record).v0;
    if (entry.ledgerMessages.ledgerSeq !== sequence) continue;
    for (const message of entry.ledgerMessages.messages) {
      if (message.statement.pledges.type !== "scpStExternalize") continue;
      const envelope = encode(message);
      // The signature is the last 64 bytes, after its length. The key is the first field, after its type.
      const statement = envelope.subarray(0, -68);
      const key = StrKey.encodeEd25519PublicKey(envelope.subarray(4, 36));
      const good = Keypair.fromPublicKey(key).verify(
        Buffer.concat([prefix, statement]),
        envelope.subarray(-64),
      );
      if (good) found.set(key, envelope);
    }
  }
  return found;
}

/**
 * When ledger `sequence` closed, in seconds, or nothing if neither the RPC nor the archive has it. `latest` is the newest one.
 * The RPC has the last week, the archive everything but the last minutes.
 */
export async function closedAt(
  network: Network,
  sequence: number,
  latest: number,
): Promise<string | undefined> {
  if (sequence > latest) return undefined;
  const { result } = await ask<{
    ledgers: { sequence: number; ledgerCloseTime: string }[];
  }>(network, "getLedgers", {
    startLedger: sequence,
    pagination: { limit: 1 },
  });
  const [ledger] = result?.ledgers ?? [];
  if (ledger?.sequence === sequence) return ledger.ledgerCloseTime;
  const header = findHeader(
    await readArchive(network, "ledger", sequence),
    sequence,
  );
  return String(xdr.LedgerHeader.fromXDR(header).scpValue.closeTime);
}

async function ask<T>(
  network: Network,
  method: string,
  params: object,
): Promise<{ result?: T; status: number }> {
  const response = await fetch(network.rpc, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const { result } = (await response.json()) as { result?: T };
  return { result, status: response.status };
}

export type Transaction = { sequence: number; outcome: Buffer };

/** In which ledger a transaction is, and what it returned and announced, as its result has the hash of. */
export async function readTransaction(
  network: Network,
  hash: string,
): Promise<Transaction> {
  const { result, status } = await ask<{
    status: string;
    ledger: number;
    resultMetaXdr: string;
  }>(network, "getTransaction", { hash });
  if (result?.status !== "SUCCESS")
    throw new Error(
      `${hash}: ${result?.status ?? status}. An RPC forgets transactions after some days`,
    );
  return {
    sequence: result.ledger,
    outcome: outcome(Buffer.from(result.resultMetaXdr, "base64")),
  };
}

/** `InvokeHostFunctionSuccessPreImage`: what a contract call returned, then all events. */
export function outcome(meta: Buffer): Buffer {
  const read = xdr.TransactionMeta.fromXDR(meta);
  if (read.type !== "v4" || !read.v4.sorobanMeta?.returnValue)
    throw new Error("the transaction called no contract");
  const events = read.v4.operations[0]!.events;
  const count = Buffer.alloc(4);
  count.writeUInt32BE(events.length);
  return Buffer.concat([
    encode(read.v4.sorobanMeta.returnValue),
    count,
    ...events.map(encode),
  ]);
}

export type Lock = {
  index: number;
  id: string;
  recipient: string;
  units: string;
};

/** The locks of `escrow` among the events of an outcome. */
export function findLocks(outcome: Buffer, escrow: string): Lock[] {
  const { events } = xdr.InvokeHostFunctionSuccessPreImage.fromXDR(outcome);
  const contract = Buffer.from(new Address(escrow).toBuffer()).toString("hex");
  const topics = Buffer.from("000000010000000f000000066c6f636b65640000", "hex");
  const locks: Lock[] = [];
  for (const [index, event] of events.entries()) {
    // ext, there is a contract, its id, type contract, body version, then the topics and the data.
    const bytes = encode(event);
    const start = `0000000000000001${contract}0000000100000000`;
    const body = bytes.subarray(48);
    if (
      bytes.subarray(0, 48).toString("hex") !== start ||
      !body.subarray(0, topics.length).equals(topics)
    )
      continue;
    const data = body.subarray(topics.length);
    // A map of three: id, recipient, units. The contract reads it strictly, so the places are fixed.
    if (data.length !== 160) continue;
    locks.push({
      index,
      id: data.subarray(32, 64).toString("hex"),
      recipient: data.subarray(92, 124).toString("hex"),
      units: (
        (data.readBigInt64BE(data.length - 16) << 64n) |
        data.readBigUInt64BE(data.length - 8)
      ).toString(),
    });
  }
  return locks;
}

export type QuorumSet = { threshold: number; validators: string[] };

/** Whom the validators themselves say they trust, about ledger `sequence`. Fails if they do not all say the same. */
export function findQuorum(file: Buffer[], sequence: number): QuorumSet {
  const sets = new Map<string, QuorumSet>();
  for (const record of file) {
    const { quorumSets, ledgerMessages } =
      xdr.ScpHistoryEntry.fromXDR(record).v0;
    if (ledgerMessages.ledgerSeq !== sequence) continue;
    for (const set of quorumSets) {
      if (set.innerSets.length > 0)
        throw new Error(
          "the validators are in groups, which nothing here knows",
        );
      const validators = set.validators
        .map((key) => StrKey.encodeEd25519PublicKey(encode(key).subarray(4)))
        .sort();
      const { threshold } = set;
      sets.set(`${threshold} ${validators.join()}`, { threshold, validators });
    }
  }
  const [set, ...others] = sets.values();
  if (!set || others.length > 0)
    throw new Error(`${sets.size} different quorum sets in ledger ${sequence}`);
  return set;
}

/** A ledger shortly before `latest` that every archive has by now. */
export const archived = (latest: number): number => checkpoint(latest) - 128;

/** The same about the newest ledger that the archive has for sure. */
export async function readQuorum(
  network: Network,
  latest: number,
): Promise<QuorumSet> {
  const sequence = archived(latest);
  return findQuorum(await readArchive(network, "scp", sequence), sequence);
}
