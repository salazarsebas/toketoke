// Reads every network, compares it with what was read before and says what differs.

import { bitcoin } from "./networks/bitcoin.ts";
import { ethereum } from "./networks/ethereum.ts";
import { solana } from "./networks/solana.ts";
import { starknet } from "./networks/starknet.ts";
import { type Believed, stellar } from "./networks/stellar.ts";
import { type Ours, thruput } from "./networks/thruput.ts";
import { type Net, Reader, type Reading, type Value } from "./read.ts";

/** What is read here of `deployments/testnet.json`. */
export interface Deployment {
  contracts: { bridge: string };
  bitcoin: { checkpoint: { height: number; hash: string } };
  routes: {
    kind: string;
    vault_address: string;
    start: number;
    rules: { withdrawal_minimum: string; fee_min_out: string };
    derivation: Record<string, string>;
  }[];
  /** Only once the route to Thruput was made. */
  thruput?: { stellar: Believed } & Ours;
}

/** `deployments/networks.json`: where each network is asked, and what it said. */
export interface Networks {
  read_at: string;
  networks: Record<
    Id,
    {
      name: string;
      urls: Record<string, string>;
      facts: Record<string, Value>;
    }
  >;
}

export type Id =
  "bitcoin" | "stellar" | "ethereum" | "solana" | "starknet" | "thruput";

export interface Change {
  fact: string;
  was: Value | null;
  now: Value;
}

export interface Result {
  id: Id;
  name: string;
  status: "same" | "different" | "unread";
  changes: Change[];
  errors: string[];
  coming: string[];
  facts: Record<string, Value>;
}

/** Facts that move a little by themselves. Less than this share is no change. */
const ROOM: Record<string, number> = {
  "payment to an unused address, gas": 0.02,
  "payment to an unused address, l2 gas": 0.05,
};

/**
 * Public addresses answer from several servers, which do not all run the same software. These facts are a list of what
 * has been seen, and only something not on it is news.
 */
const ONE_OF = new Set([
  "client",
  "solana-core",
  "feature set of the software",
]);

function same(fact: string, was: Value | undefined, now: Value): boolean {
  if (ONE_OF.has(fact) && Array.isArray(was)) return was.includes(String(now));
  const room = ROOM[fact];
  if (room !== undefined && typeof was === "number" && typeof now === "number")
    return Math.abs(now - was) <= was * room;
  return JSON.stringify(was) === JSON.stringify(now);
}

/** A fact that was not read is no change. One that was never recorded is. */
export function compare(
  recorded: Record<string, Value>,
  read: Record<string, Value>,
): Change[] {
  return Object.entries(read)
    .filter(([fact, now]) => !same(fact, recorded[fact], now))
    .map(([fact, now]) => ({ fact, was: recorded[fact] ?? null, now }));
}

/** Reads one network. It needs the addresses of the deployment, which `deployments/testnet.json` has. */
export async function readNetwork(
  id: Id,
  urls: Record<string, string>,
  deployment: Deployment,
  net: Net,
): Promise<Reading> {
  const read = new Reader();
  const route = (kind: string) => {
    const found = deployment.routes.find((r) => r.kind === kind);
    if (!found) throw new Error(`no ${kind} route in the deployment`);
    return found;
  };
  const rpc = urls.rpc!;
  switch (id) {
    case "bitcoin":
      await bitcoin(read, net, rpc, deployment.bitcoin.checkpoint);
      break;
    case "stellar":
      await stellar(
        read,
        net,
        { rpc, horizon: urls.horizon!, archive: urls.archive! },
        deployment.contracts.bridge,
        deployment.thruput?.stellar,
      );
      break;
    case "ethereum":
      await ethereum(read, net, rpc, route("ethereum").vault_address);
      break;
    case "solana": {
      const { derivation, rules } = route("solana");
      await solana(read, net, rpc, {
        program: derivation.program!,
        // The rules count units of the token, which are 100 lamports each.
        lamports:
          (BigInt(rules.withdrawal_minimum) - BigInt(rules.fee_min_out)) * 100n,
      });
      break;
    }
    case "starknet": {
      const { vault_address, derivation, start } = route("starknet");
      await starknet(read, net, rpc, {
        vault: vault_address,
        coin: derivation.coin!,
        depositClass: derivation.class_hash!,
        start,
      });
      break;
    }
    case "thruput":
      await thruput(read, net, rpc, deployment.thruput);
      break;
    default:
      throw new Error(`no reader for ${String(id)}`);
  }
  return read.reading;
}

export async function watch(
  recorded: Networks,
  deployment: Deployment,
  net: Net,
): Promise<Result[]> {
  const entries = Object.entries(recorded.networks) as [
    Id,
    Networks["networks"][Id],
  ][];
  // Side by side, so that one that does not answer holds up and hides nobody else.
  return Promise.all(
    entries.map(async ([id, { name, urls, facts }]) => {
      const read = await readNetwork(id, urls, deployment, net).catch(
        (error: unknown): Reading => ({
          facts: {},
          errors: [error instanceof Error ? error.message : String(error)],
          coming: [],
        }),
      );
      const changes = compare(facts, read.facts);
      const status = changes.length
        ? "different"
        : read.errors.length
          ? "unread"
          : "same";
      return { id, name, status, changes, ...read };
    }),
  );
}

/** 0 the same, 2 something differs, 1 something could not be read and nothing differs. */
export function exitCode(results: Result[]): 0 | 1 | 2 {
  if (results.some((r) => r.status === "different")) return 2;
  return results.some((r) => r.status === "unread") ? 1 : 0;
}

/**
 * What a network said, made harmless for a table and an issue: in a code span nothing is a mention or a link, and
 * without pipes, backticks and line breaks nothing leaves it.
 */
function quote(value: unknown): string {
  const text = String(value)
    .replace(/[`|\r\n\t]+/g, " ")
    .slice(0, 100);
  return `\`${text}\``;
}

function describe({ fact, was, now }: Change): string {
  if (Array.isArray(now)) {
    const before = Array.isArray(was) ? was : [];
    const moved = [
      ...now.filter((x) => !before.includes(x)).map((x) => `+${x}`),
      ...before.filter((x) => !now.includes(x)).map((x) => `-${x}`),
    ];
    const more = moved.length > 4 ? ` and ${moved.length - 4} more` : "";
    return `${fact}: ${moved.slice(0, 4).map(quote).join(" ")}${more}`;
  }
  return `${fact}: ${was === null ? "new" : quote(was)} -> ${quote(now)}`;
}

/** One row for each network, in Markdown. */
export function table(results: Result[]): string {
  const rows = results.map((r) => {
    const notes = [
      ...r.changes.map(describe),
      ...r.errors.map((e) => `not read: ${quote(e)}`),
      ...r.coming.map((c) => `announced: ${quote(c)}`),
    ];
    return `| ${r.name} | ${r.status} | ${notes.join("<br>")} |`;
  });
  return ["| Network | | What |", "| --- | --- | --- |", ...rows].join("\n");
}

/** The record with what was read now. What could not be read stays as it was. */
export function record(
  recorded: Networks,
  results: Result[],
  at: string,
): Networks {
  const networks = structuredClone(recorded.networks);
  for (const { id, facts } of results)
    for (const [fact, now] of Object.entries(facts)) {
      const was = networks[id].facts[fact];
      networks[id].facts[fact] = ONE_OF.has(fact)
        ? [...new Set([...(Array.isArray(was) ? was : []), String(now)])].sort()
        : now;
    }
  return { read_at: at, networks };
}
