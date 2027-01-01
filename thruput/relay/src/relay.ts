/**
 * Looks for locks on Stellar and proves them on Thruput. Nobody has to believe a relay, and anybody can run one: the
 * contracts check everything, and the recipient is in the lock. The bridge knows what was paid, and what waits is in a file.
 */
import { Address, StrKey } from "@stellar/stellar-sdk";
import type { ContractAddress } from "@thruputchain/client";

import { build } from "../../builder/src/build.ts";
import type { Call } from "../../builder/src/calls.ts";
import { checkpoint, type Network } from "../../builder/src/stellar.ts";
import { Locks } from "./locks.ts";
import { plan } from "./plan.ts";
import {
  available,
  type Client,
  cost,
  hex,
  invocation,
  knows,
  paid,
  pay as payFor,
  reason,
  type Settings,
  settings,
  type Wallet,
} from "./thruput.ts";

export interface Setup {
  stellar: Network;
  client: Client;
  wallet: Wallet;
  bridge: ContractAddress;
  /** Where the locks are kept that wait. */
  file?: string;
  log?: (line: string) => void;
}

export class Relay {
  private readonly locks: Locks;
  /** What was said about a transaction last, so that the same is not said every minute. */
  private readonly said = new Map<string, string>();

  private constructor(
    private readonly setup: Setup,
    readonly contracts: Record<Call["contract"], ContractAddress>,
    /** What the client on Thruput believes, and the escrow the bridge pays for. Both are final. */
    readonly wanted: { escrow: string; quorum: number; validators: string[] },
    private readonly settings: Settings,
  ) {
    const { stellar, file, log } = setup;
    this.locks = new Locks(stellar, wanted.escrow, file, log);
  }

  static async open(setup: Setup): Promise<Relay> {
    const found = await settings(setup.client, setup.bridge);
    const { rules, trust } = found;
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
      found,
    );
  }

  /** One look at Stellar and one attempt at everything that is not paid. */
  async round(): Promise<void> {
    const { client, bridge } = this.setup;
    const latest = await this.locks.look((id) => paid(client, bridge, id));
    for (const [hash, lock] of this.locks.waiting) {
      // The archive gets ledgers in files of 64, and the proof needs the one after the lock's too.
      if (latest <= checkpoint(lock.sequence + 1)) continue;
      const said = await this.pay(hash).catch(reason);
      if (said === undefined) this.said.delete(hash);
      else if (said !== this.said.get(hash)) {
        this.log(`${hash}: ${said}`);
        this.said.set(hash, said);
      }
    }
  }

  /** Pays the locks of one Stellar transaction. Gives the reason if something is left for later. */
  async pay(hash: string): Promise<string | undefined> {
    const { client, wallet, bridge, stellar } = this.setup;
    const seen = this.locks.waiting.get(hash);
    const open = async (id: string) => !(await paid(client, bridge, id));
    // Another relay may have been faster, and then there is no need to read the archive.
    if (seen && !(await any(seen.ids, open))) {
      this.locks.done(hash);
      return undefined;
    }

    const { sequence, locks, calls } = await build(
      stellar,
      hash,
      this.wanted,
      seen,
    );
    const done = new Set<string>();
    for (const { id } of locks) if (!(await open(id))) done.add(id);
    const { send: todo, later } = plan(locks, calls, {
      ledger: await knows(client, this.contracts.client, sequence),
      paid: done,
      available: await available(client, bridge),
    });
    for (const call of todo) {
      const units = await cost(
        client,
        this.contracts,
        this.settings,
        wallet.account.address,
        call,
      );
      const receipt = await payFor(
        wallet,
        this.contracts[call.contract],
        units,
        invocation(this.contracts, call),
      );
      this.log(
        `${hash}: ${call.contract}.${call.method} in ${hex(receipt.transactionHash)}, ${receipt.gasUsed} gas, ${units} for what it stores`,
      );
    }
    if (later.length > 0)
      return `${later.length} of ${locks.length} locks wait for the limit`;
    this.locks.done(hash);
    return undefined;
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
