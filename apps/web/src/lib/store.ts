// What this browser needs to show a transfer's instructions again: the request and
// its key. Sending both again returns the same transfer, which is checked again. It also
// keeps the way back of a deposit and what was signed, neither of which may depend on the
// server.
import type { TransferRequest } from "toketoke";

import type { Pending } from "./landing.ts";
import type { Recovery } from "./recovery.ts";
import type { WayBack } from "./way-back.ts";

export interface Saved {
  request: TransferRequest;
  key: string;
  recovery?: Recovery;
  /** Of a deposit to a vault. */
  way?: WayBack;
}

const NAME = "toketoke.transfers";
const SENT = "toketoke.sent";
/** For what has to survive on this page even when the browser keeps nothing. */
const here = new Map<string, Pending | null>();

function read<T>(name: string): Record<string, T> {
  try {
    return JSON.parse(localStorage.getItem(name) ?? "{}", (field, value) =>
      field === "units" ? BigInt(value as string) : (value as unknown),
    ) as Record<string, T>;
  } catch {
    return {};
  }
}

/** False when the browser did not keep it: storage is full or blocked. */
function write(name: string, id: string, value: unknown): boolean {
  try {
    localStorage.setItem(
      name,
      JSON.stringify({ ...read(name), [id]: value }, (_, v: unknown) =>
        typeof v === "bigint" ? String(v) : v,
      ),
    );
    return true;
  } catch {
    return false;
  }
}

export const load = (id: string): Saved | null => read<Saved>(NAME)[id] ?? null;

export const save = (id: string, saved: Saved): boolean =>
  write(NAME, id, saved);

/** A transaction that was sent, by what it was for, such as `sent:tr_…`. */
export const pending = (name: string): Pending | null =>
  here.has(name) ? here.get(name)! : (read<Pending>(SENT)[name] ?? null);

export function keep(name: string, value: Pending | null): void {
  here.set(name, value);
  write(SENT, name, value);
}
