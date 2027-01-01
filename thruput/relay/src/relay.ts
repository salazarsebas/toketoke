/**
 * Looks for locks on Stellar and proves them on Thruput. Nobody has to believe a relay, and anybody can run one: the
 * contracts check everything, and the recipient is in the lock. It keeps nothing, because the bridge knows what was paid.
 */
import { Address, rpc, scValToNative, StrKey, xdr } from "@stellar/stellar-sdk";
import type { ContractAddress } from "@thruputchain/client";

import { build } from "../../builder/src/build.ts";
import type { Call } from "../../builder/src/calls.ts";
import { checkpoint, type Network } from "../../builder/src/stellar.ts";
import { plan } from "./plan.ts";
import {
  available,
  type Client,
  hex,
  knows,
  paid,
  reason,
  send,
  settings,
  type Wallet,
} from "./thruput.ts";

const TOPIC = xdr.ScVal.scvSymbol("locked").toXdr("base64");
const PAGE = 1000;

/** A Stellar transaction with locks that may not be paid yet. */
interface Waiting {
  sequence: number;
  ids: string[];
  /** What was said about it last, so that the same is not said every minute. */
  said?: string;
}

export interface Setup {
  stellar: Network;
  client: Client;
  wallet: Wallet;
  bridge: ContractAddress;
  log?: (line: string) => void;
}

export class Relay {
  private readonly waiting = new Map<string, Waiting>();
  private readonly server: rpc.Server;
  private cursor?: string;

  private constructor(
    private readonly setup: Setup,
    readonly contracts: Record<Call["contract"], ContractAddress>,
    /** What the client on Thruput believes, and the escrow the bridge pays for. Both are final. */
    readonly wanted: { escrow: string; quorum: number; validators: string[] },
  ) {
    this.server = new rpc.Server(setup.stellar.rpc, {
      allowHttp: setup.stellar.rpc.startsWith("http://"),
    });
  }

  static async open(setup: Setup): Promise<Relay> {
    const { rules, trust } = await settings(setup.client, setup.bridge);
    return new Relay(
      setup,
      { bridge: setup.bridge, client: rules.client },
      {
        escrow: Address.contract(Buffer.from(rules.escrow)).toString(),
        quorum: Number(trust.quorum),
        validators: trust.validators.map((key) =>
          StrKey.encodeEd25519PublicKey(Buffer.from(key)),
        ),
      },
    );
  }

  /** One look at Stellar and one attempt at everything that is not paid. */
  async round(): Promise<void> {
    const latest = await this.look();
    for (const [hash, lock] of this.waiting) {
      // The archive gets ledgers in files of 64, and the proof needs the one after the lock's too.
      if (latest <= checkpoint(lock.sequence + 1)) continue;
      const said = await this.pay(hash).catch(reason);
      if (said === undefined) this.waiting.delete(hash);
      else if (said !== lock.said) this.log(`${hash}: ${said}`);
      lock.said = said;
    }
  }

  /** Finds new locks, at first as far back as the RPC remembers, which is about a week. */
  private async look(): Promise<number> {
    let start: number | undefined;
    if (!this.cursor) start = (await this.server.getHealth()).oldestLedger + 1;
    for (;;) {
      const filters = [
        {
          type: "contract" as const,
          contractIds: [this.wanted.escrow],
          topics: [[TOPIC]],
        },
      ];
      const page = await this.server.getEvents(
        this.cursor
          ? { filters, cursor: this.cursor, limit: PAGE }
          : { filters, startLedger: start!, limit: PAGE },
      );
      for (const event of page.events) {
        const { id } = scValToNative(event.value) as { id: Uint8Array };
        await this.found(event.txHash, event.ledger, hex(id));
      }
      const moved = page.cursor !== this.cursor;
      this.cursor = page.cursor;
      if (!moved || ledgerOf(page.cursor) >= page.latestLedger)
        return page.latestLedger;
    }
  }

  private async found(hash: string, sequence: number, id: string) {
    const { client, bridge } = this.setup;
    if (await paid(client, bridge, id)) return;
    this.log(`${hash}: lock ${id} in ledger ${sequence}`);
    const known = this.waiting.get(hash);
    if (known) known.ids.push(id);
    else this.waiting.set(hash, { sequence, ids: [id] });
  }

  /** Pays the locks of one Stellar transaction. Gives the reason if something is left for later. */
  async pay(hash: string): Promise<string | undefined> {
    const { client, wallet, bridge, stellar } = this.setup;
    const ids = this.waiting.get(hash)?.ids;
    const open = async (id: string) => !(await paid(client, bridge, id));
    // Another relay may have been faster, and then there is no need to read the archive.
    if (ids && !(await any(ids, open))) return undefined;

    const { sequence, locks, calls } = await build(stellar, hash, this.wanted);
    const done = new Set<string>();
    for (const { id } of locks) if (!(await open(id))) done.add(id);
    const { send: todo, later } = plan(locks, calls, {
      ledger: await knows(client, this.contracts.client, sequence),
      paid: done,
      available: await available(client, bridge),
    });
    for (const call of todo) {
      const receipt = await send(wallet, this.contracts, call);
      this.log(
        `${hash}: ${call.contract}.${call.method} in ${hex(receipt.transactionHash)}, ${receipt.gasUsed} gas`,
      );
    }
    return later.length > 0
      ? `${later.length} of ${locks.length} locks wait for the limit`
      : undefined;
  }

  private log(line: string) {
    (this.setup.log ?? console.log)(line);
  }
}

async function any<T>(
  values: T[],
  holds: (value: T) => Promise<boolean>,
): Promise<boolean> {
  for (const value of values) if (await holds(value)) return true;
  return false;
}

/** The ledger that a cursor of the RPC is in: the upper half of its number. */
const ledgerOf = (cursor: string): number =>
  Number(BigInt(cursor.split("-")[0]!) >> 32n);
