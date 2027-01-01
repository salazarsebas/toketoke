import type { Call } from "../../builder/src/calls.ts";
import type { Lock } from "../../builder/src/stellar.ts";

export interface Known {
  /** Whether the client has the ledger already. */
  ledger: boolean;
  /** Ids of the locks that were paid. */
  paid: Set<string>;
  /** Most that can be created now. */
  available: bigint;
}

export interface Plan {
  send: Call[];
  /** Locks that do not fit now. They can be proven again at any time. */
  later: Lock[];
}

/** Which of the builder's calls are still worth sending. `calls` has one mint for each of `locks`, in their order. */
export function plan(locks: Lock[], calls: Call[], known: Known): Plan {
  const isMint = ({ method }: Call) =>
    method === "mint" || method === "mint_resumed";
  const mints = calls.filter(isMint);
  if (mints.length !== locks.length)
    throw new Error("there has to be one mint for each lock");
  let { available } = known;
  const pay: Call[] = [];
  const later: Lock[] = [];
  for (const [i, lock] of locks.entries()) {
    if (known.paid.has(lock.id)) continue;
    const units = BigInt(lock.units);
    if (units > available) {
      later.push(lock);
      continue;
    }
    available -= units;
    pay.push(mints[i]!);
  }
  if (pay.length === 0) return { send: [], later };
  const before = calls.filter(
    (call) => !isMint(call) && !(known.ledger && call.contract === "client"),
  );
  return { send: [...before, ...pay], later };
}
