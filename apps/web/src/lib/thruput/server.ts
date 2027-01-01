// What the server says about XLM on Thruput. Only for showing: nothing signed takes an
// address from here.
import type { Amount } from "toketoke";

import type { ThruputSettings } from "./pin.ts";

export interface Direction {
  status: "open" | "stopped" | "unavailable";
  until: string | null;
  available: Amount;
  minimumFee: Amount;
  nextFee: { minimum: Amount; from: string } | null;
}

export interface Overview {
  contracts: Record<
    "escrow" | "token" | "operators" | "cosigners" | "bridge" | "client",
    string
  > & { network: string };
  /** How much more the escrow takes before it holds all that may exist on Thruput. */
  room: bigint;
  toThruput: Direction;
  toStellar: Direction;
}

export interface Transaction {
  chain: string;
  hash: string;
}

export interface Lock {
  status: "proving" | "completed";
  sender: string;
  recipient: string;
  sent: Amount;
  fee: Amount;
  received: Amount;
  createdAt: string;
  transaction: Transaction;
}

export interface Burn {
  status: "authorizing" | "on_hold" | "completed";
  reason: string | null;
  sender: string;
  recipient: string;
  sent: Amount;
  fee: Amount | null;
  received: Amount | null;
  createdAt: string;
  transaction: Transaction | null;
}

/** Thrown when the server does not have what was asked for. */
export class Missing extends Error {}

type Json = Record<string, unknown>;

const object = (v: unknown): Json => {
  if (!v || typeof v !== "object") throw new Error("unreadable answer");
  return v as Json;
};
const text = (v: unknown): string => {
  if (typeof v !== "string") throw new Error("unreadable answer");
  return v;
};
const optional = <T>(v: unknown, read: (v: unknown) => T): T | null =>
  v === null || v === undefined ? null : read(v);
const oneOf = <T extends string>(v: unknown, list: readonly T[]): T => {
  if (!list.includes(v as T)) throw new Error("unreadable answer");
  return v as T;
};
const amount = (v: unknown): Amount => {
  const { units, decimals } = object(v);
  if (decimals !== 7 || !/^\d{1,30}$/.test(text(units)))
    throw new Error("unreadable answer");
  return { units: BigInt(text(units)), decimals: 7 };
};
const transaction = (v: unknown): Transaction => {
  const t = object(v);
  return { chain: text(t.chain), hash: text(t.hash) };
};

async function get(path: string): Promise<Json> {
  const response = await fetch(`/v1/thruput${path}`, {
    signal: AbortSignal.timeout(15_000),
  });
  if (response.status === 404) throw new Missing("not found");
  if (!response.ok) throw new Error(`the server answered ${response.status}`);
  return object(await response.json());
}

const direction = (v: unknown): Direction => {
  const d = object(v);
  return {
    status: oneOf(d.status, ["open", "stopped", "unavailable"]),
    until: optional(d.until, text),
    available: amount(d.available),
    minimumFee: amount(d.minimum_fee),
    nextFee: optional(d.next_minimum_fee, (n) => ({
      minimum: amount(object(n).minimum),
      from: text(object(n).from),
    })),
  };
};

export async function overview(): Promise<Overview> {
  const body = await get("");
  const stellar = object(body.stellar);
  const thruput = object(body.thruput);
  return {
    contracts: {
      escrow: text(stellar.escrow),
      token: text(stellar.token),
      operators: text(stellar.operators),
      cosigners: text(stellar.cosigners),
      network: text(thruput.network),
      bridge: text(thruput.bridge),
      client: text(thruput.client),
    },
    room: amount(object(body.limits).ceiling).units - amount(body.locked).units,
    toThruput: direction(body.to_thruput),
    toStellar: direction(body.to_stellar),
  };
}

/** True when the server names other contracts than the ones this page was built with. */
export const differs = (
  pinned: ThruputSettings,
  { contracts }: Overview,
): boolean =>
  contracts.escrow !== pinned.escrow ||
  contracts.token !== pinned.token ||
  contracts.operators !== pinned.operators ||
  contracts.cosigners !== pinned.cosigners ||
  contracts.network !== pinned.network ||
  contracts.bridge !== pinned.bridgeAddress ||
  contracts.client !== pinned.client;

export async function readLock(id: string): Promise<Lock> {
  const b = await get(`/locks/${encodeURIComponent(id)}`);
  return {
    status: oneOf(b.status, ["proving", "completed"]),
    sender: text(b.sender),
    recipient: text(b.recipient),
    sent: amount(b.sent),
    fee: amount(b.fee),
    received: amount(b.received),
    createdAt: text(b.created_at),
    transaction: transaction(b.transaction),
  };
}

export async function readBurn(number: string): Promise<Burn> {
  const b = await get(`/burns/${encodeURIComponent(number)}`);
  return {
    status: oneOf(b.status, ["authorizing", "on_hold", "completed"]),
    reason: optional(b.reason, text),
    sender: text(b.sender),
    recipient: text(b.recipient),
    sent: amount(b.sent),
    fee: optional(b.fee, amount),
    received: optional(b.received, amount),
    createdAt: text(b.created_at),
    transaction: optional(b.transaction, transaction),
  };
}
