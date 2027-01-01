// The numbers and the words of both directions.
import type { Burn, Lock } from "./server.ts";

export const XLM = (units: bigint) => ({ units, decimals: 7 });

/** What the escrow keeps: its share, but never less than the smallest fee. */
export function fee(units: bigint, least: bigint, ppm: bigint): bigint {
  const share = (units * ppm) / 1_000_000n;
  return share > least ? share : least;
}

export interface Step {
  name: string;
  at: "done" | "now" | "later";
  text: string;
}

/** `locked` is false while it is not known that the transaction is in a ledger. */
export function lockSteps(lock: Lock | null, locked: boolean): Step[] {
  const done = lock?.status === "completed";
  const later = (now: boolean) => (done ? "done" : now ? "now" : "later");
  return [
    {
      name: "Locked on Stellar",
      at: locked ? "done" : "now",
      text: "Your XLM goes into the escrow contract, with the recipient on Thruput.",
    },
    {
      name: "Ledger closed by Stellar's validators",
      at: locked ? "done" : "later",
      text: "They sign the ledger that holds your transaction.",
    },
    {
      name: "Proven on Thruput",
      at: later(locked),
      text: "A contract there checks those signatures. Our relay brings the ledger, once Stellar's public archive has it, but anybody can. No guardian takes part. The server does not say how far this is, only when the tokens are made.",
    },
    {
      name: "tkXLM made",
      at: done ? "done" : "later",
      text: "The tokens are in the recipient's balance.",
    },
  ];
}

export function burnSteps(burn: Burn | null, burned: boolean): Step[] {
  const done = burn?.status === "completed";
  return [
    {
      name: "Burned on Thruput",
      at: burned ? "done" : "now",
      text: "The tokens are destroyed. This cannot be undone.",
    },
    {
      name: "Guardians sign",
      at: done ? "done" : burned ? "now" : "later",
      text: "A quorum of both guardian groups signs the release, and it is sent to the escrow.",
    },
    {
      name: "Paid on Stellar",
      at: done ? "done" : "later",
      text: "The escrow sends the XLM to the recipient.",
    },
  ];
}

/** What an on-hold reason means for the person waiting. */
export function holdText(reason: string | null, until: string | null): string {
  if (reason === "stopped")
    return `A watcher has stopped payouts for a while${until ? `, at the latest until ${until}` : ""}. The stop ends by itself. Your burn stays owed and is paid afterwards. You have nothing to do.`;
  if (reason === "limit_reached")
    return "The escrow has paid out as much as it may for now. Its limit refills over time and your burn is paid then. You have nothing to do.";
  if (reason === "refused")
    return "The escrow refused the payment. The usual reason is that the recipient does not exist on Stellar: fund that account, or deploy that contract. It is tried again by itself.";
  return "It is waiting and is tried again. Your burn stays owed.";
}
