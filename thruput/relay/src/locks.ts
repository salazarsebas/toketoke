/**
 * Locks on Stellar that may not be proven yet. An RPC forgets events and transactions after about a week, and a lock can wait
 * longer than that for its proof. So all that the RPC has to say is kept in a file as soon as a lock is seen.
 */
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";

import { rpc, scValToNative, xdr } from "@stellar/stellar-sdk";

import {
  type Network,
  readTransaction,
  type Transaction,
} from "../../builder/src/stellar.ts";

const TOPIC = xdr.ScVal.scvSymbol("locked").toXdr("base64");
const PAGE = 1000;

/** A Stellar transaction with locks. */
export interface Waiting extends Transaction {
  ids: string[];
}

interface Kept {
  escrow: string;
  cursor?: string;
  /** By the hash of the transaction, and the outcome in hex. */
  waiting: Record<string, { sequence: number; ids: string[]; outcome: string }>;
}

export class Locks {
  readonly waiting = new Map<string, Waiting>();
  private readonly server: rpc.Server;
  private cursor?: string;

  constructor(
    private readonly stellar: Network,
    private readonly escrow: string,
    /** Nothing is kept without one. */
    private readonly file?: string,
    private readonly log: (line: string) => void = console.log,
  ) {
    this.server = new rpc.Server(stellar.rpc, {
      allowHttp: stellar.rpc.startsWith("http://"),
    });
    if (!file || !existsSync(file)) return;
    const kept = JSON.parse(readFileSync(file, "utf8")) as Kept;
    if (kept.escrow !== escrow)
      throw new Error(`${file} is about another escrow, ${kept.escrow}`);
    this.cursor = kept.cursor;
    for (const [hash, { outcome, ...lock }] of Object.entries(kept.waiting))
      this.waiting.set(hash, { ...lock, outcome: Buffer.from(outcome, "hex") });
  }

  /**
   * Finds new locks that `isPaid` does not know, at first as far back as the RPC remembers, later from where the last look
   * ended. Gives the newest ledger.
   */
  async look(isPaid: (id: string) => Promise<boolean>): Promise<number> {
    const oldest = (await this.server.getHealth()).oldestLedger + 1;
    if (this.cursor && ledgerOf(this.cursor) < oldest) {
      this.log(
        `the RPC has forgotten what came after ledger ${ledgerOf(this.cursor)}: prove a lock between that and ${oldest} by its transaction`,
      );
      this.cursor = undefined;
    }
    const filters = [
      {
        type: "contract" as const,
        contractIds: [this.escrow],
        topics: [[TOPIC]],
      },
    ];
    for (;;) {
      const page = await this.server.getEvents(
        this.cursor
          ? { filters, cursor: this.cursor, limit: PAGE }
          : { filters, startLedger: oldest, limit: PAGE },
      );
      for (const { txHash, ledger, value } of page.events) {
        const { id } = scValToNative(value) as { id: Uint8Array };
        const name = Buffer.from(id).toString("hex");
        // If this fails the cursor stays, and the next look sees the page again.
        if (await isPaid(name)) continue;
        await this.found(txHash, ledger, name);
      }
      const moved = page.cursor !== this.cursor;
      this.cursor = page.cursor;
      this.save();
      if (!moved || ledgerOf(page.cursor) >= page.latestLedger)
        return page.latestLedger;
    }
  }

  /** All locks of this transaction are paid. */
  done(hash: string) {
    if (this.waiting.delete(hash)) this.save();
  }

  private async found(hash: string, sequence: number, id: string) {
    const known = this.waiting.get(hash);
    if (known?.ids.includes(id)) return;
    this.log(`${hash}: lock ${id} in ledger ${sequence}`);
    if (known) known.ids.push(id);
    else
      this.waiting.set(hash, {
        ...(await readTransaction(this.stellar, hash)),
        ids: [id],
      });
  }

  private save() {
    if (!this.file) return;
    const waiting = [...this.waiting].map(([hash, lock]) => [
      hash,
      { ...lock, outcome: lock.outcome.toString("hex") },
    ]);
    const kept: Kept = {
      escrow: this.escrow,
      cursor: this.cursor,
      waiting: Object.fromEntries(waiting) as Kept["waiting"],
    };
    // In one step, so that a crash leaves the old file or the new one.
    writeFileSync(`${this.file}.tmp`, `${JSON.stringify(kept, null, 2)}\n`);
    renameSync(`${this.file}.tmp`, this.file);
  }
}

/** The ledger that a cursor of the RPC is in: the upper half of its number. */
const ledgerOf = (cursor: string): number =>
  Number(BigInt(cursor.split("-")[0]!) >> 32n);
