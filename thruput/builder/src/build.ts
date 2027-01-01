/** From the hash of a Stellar transaction to the calls that pay its locks on Thruput. */
import { bringLedger, type Call, mint, PIECE } from "./calls.ts";
import {
  findHeader,
  findLocks,
  findResults,
  findSet,
  findStatements,
  type Lock,
  type Network,
  readArchive,
  readTransaction,
  sha256,
  type Transaction,
} from "./stellar.ts";

export type Parts = {
  sequence: number;
  header: Buffer;
  statements: Map<string, Buffer>;
  set: Buffer;
  results: Buffer;
  cuts: number[];
};

/** All that the archive has about ledger `sequence` and the decision after it. */
export async function readParts(
  network: Network,
  sequence: number,
): Promise<Parts> {
  // The statements about a ledger name the one before it, and two such ledgers can be in different files.
  const [ledger, results, transactions, scp] = await Promise.all([
    readArchive(network, "ledger", sequence),
    readArchive(network, "results", sequence),
    readArchive(network, "transactions", sequence + 1),
    readArchive(network, "scp", sequence + 1),
  ]);
  return {
    sequence,
    header: findHeader(ledger, sequence),
    statements: findStatements(scp, sequence + 1, network),
    set: findSet(transactions, sequence + 1),
    ...findResults(results, sequence),
  };
}

export type Wanted = {
  /** A C... address. */
  escrow: string;
  /** How many statements the client wants. */
  quorum: number;
  /** G... addresses the client believes. All that signed if not given. */
  validators?: string[];
  piece?: number;
};

export async function build(
  network: Network,
  hash: string,
  wanted: Wanted,
  /** What the RPC said about it. It is asked if this is not given, and forgets a transaction after about a week. */
  seen?: Transaction,
): Promise<{ sequence: number; locks: Lock[]; calls: Call[] }> {
  const { sequence, outcome } = seen ?? (await readTransaction(network, hash));
  const locks = findLocks(outcome, wanted.escrow);
  if (locks.length === 0)
    throw new Error(`${hash} locked nothing in ${wanted.escrow}`);
  const parts = await readParts(network, sequence);
  // Found out here, for nothing, and not by a transaction that somebody pays for.
  if (!parts.results.includes(sha256(outcome)))
    throw new Error("the RPC and the archive do not agree about the outcome");
  const mints = mint(
    {
      ...parts,
      transaction: Buffer.from(hash, "hex"),
      outcome,
      indexes: locks.map((lock) => lock.index),
    },
    wanted.piece ?? PIECE,
  );
  let next = 0;
  for (const call of mints)
    if (call.stores === "lock") call.recipient = locks[next++]!.recipient;
  const calls = [
    ...bringLedger(
      sequence,
      parts.header,
      choose(parts.statements, wanted),
      parts.set,
      wanted.piece ?? PIECE,
    ),
    ...mints,
  ];
  return { sequence, locks, calls };
}

export function choose(
  statements: Map<string, Buffer>,
  wanted: Pick<Wanted, "quorum" | "validators">,
): Buffer[] {
  const known = [...statements]
    .filter(([key]) => wanted.validators?.includes(key) ?? true)
    .map(([, statement]) => statement);
  if (known.length < wanted.quorum)
    throw new Error(
      `the archive has ${known.length} statements of the validators, ${wanted.quorum} are needed`,
    );
  return known.slice(0, wanted.quorum);
}
