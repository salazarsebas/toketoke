import { describe, expect, test } from "bun:test";
import { gzipSync } from "node:zlib";

import { StrKey } from "@stellar/stellar-sdk";

import { archived } from "../../../thruput/builder/src/stellar.ts";
import { depositRehearsal } from "../src/networks/ethereum.ts";
import { selector } from "../src/networks/starknet.ts";
import { type Believed, validators } from "../src/networks/stellar.ts";
import { net, Reader, Refused, Unread } from "../src/read.ts";
import {
  compare,
  type Deployment,
  exitCode,
  type Networks,
  record,
  table,
  watch,
} from "../src/watch.ts";

const FUTURENET = "https://thruput.test";
const SIGNET = "https://signet.test/api";

const thruput: Record<string, unknown> = {
  getNetworkInfo: { networkHash: "one" },
  getVersionInfo: {
    releaseVersion: "0.1.38",
    implementation: "0.48.0",
    wireFormat: "14.7.0",
    bundleManifestDigest: "sha256:00",
    supportedMethods: ["b", "a"],
  },
  getChainConfig: {
    execution: {
      configHash: "c",
      effectiveLimits: { maxRv32ArtifactVersion: 7 },
    },
  },
};

/** Thruput answers as `results` say, signet never does. */
function fake(results = thruput) {
  return net(
    (url, init) => {
      if (url !== FUTURENET) return Promise.reject(new Error("nobody there"));
      const { method, params } = JSON.parse(init?.body as string) as {
        method: string;
        params?: { address?: string };
      };
      const result = results[method + (params?.address ?? "")];
      return Promise.resolve(Response.json({ jsonrpc: "2.0", result }));
    },
    0,
    1000,
  );
}

const recorded: Networks = {
  read_at: "",
  networks: {
    thruput: {
      name: "Thruput Futurenet",
      urls: { rpc: FUTURENET },
      facts: {},
    },
    bitcoin: {
      name: "Bitcoin signet",
      urls: { rpc: SIGNET },
      facts: { genesis: "g" },
    },
  } as unknown as Networks["networks"],
};
const deployment = {
  bitcoin: { checkpoint: { height: 1, hash: "h" } },
} as Deployment;

/** The record as it is after a first look. */
async function known(): Promise<Networks> {
  return record(recorded, await watch(recorded, deployment, fake()), "now");
}

describe("watch", () => {
  test("a network that does not answer hides no other and is no change", async () => {
    const results = await watch(await known(), deployment, fake());
    expect(results.map((r) => [r.id, r.status])).toEqual([
      ["thruput", "same"],
      ["bitcoin", "unread"],
    ]);
    expect(exitCode(results)).toBe(1);
    expect(table(results)).toContain("nobody there");
  });

  test("a reset is a change, also while another network is silent", async () => {
    const results = await watch(
      await known(),
      deployment,
      fake({ ...thruput, getNetworkInfo: { networkHash: "two" } }),
    );
    expect(exitCode(results)).toBe(2);
    expect(results[0]!.changes).toEqual([
      { fact: "network hash", was: "one", now: "two" },
    ]);
  });

  test("an answer without the field is not read, not a change", async () => {
    const results = await watch(
      await known(),
      deployment,
      fake({ ...thruput, getNetworkInfo: {} }),
    );
    expect(results[0]!.status).toBe("unread");
  });

  test("a contract of ours with few coins is a change, an amount is not", async () => {
    const withOurs = {
      ...deployment,
      thruput: { client_address: "C", bridge_address: "B" },
    } as Deployment;
    const look = async (known: Networks, client: string, bridge: string) =>
      watch(
        known,
        withOurs,
        fake({
          ...thruput,
          getBalanceC: { rawBalance: client },
          getBalanceB: { rawBalance: bridge },
        }),
      );
    const first = await look(recorded, "20000000", "19000000");
    const known = record(recorded, first, "now");
    const later = await look(known, "18000000", "5000000");
    expect(later[0]!.status).toBe("same");
    const low = await look(known, "18000000", "4999999");
    expect(low[0]!.changes).toEqual([
      {
        fact: "coins of the bridge",
        was: "enough",
        now: "low, send some to B",
      },
    ]);
  });

  test("what could not be read stays in the record", async () => {
    const next = await known();
    expect(next.networks.bitcoin.facts).toEqual({ genesis: "g" });
  });
});

describe("compare", () => {
  test("gas may move a little and no more", () => {
    const fact = "payment to an unused address, gas";
    expect(compare({ [fact]: 207_000 }, { [fact]: 207_400 })).toEqual([]);
    expect(compare({ [fact]: 21_000 }, { [fact]: 207_000 })).toHaveLength(1);
  });

  test("another server of the same address is news only once", () => {
    const seen = { client: ["Geth 1.17.12", "reth 2.12.1"] };
    expect(compare(seen, { client: "reth 2.12.1" })).toEqual([]);
    expect(compare(seen, { client: "Geth 1.18.0" })).toHaveLength(1);
  });
});

test("what a network says cannot mention anybody or leave its cell", () => {
  const written = table([
    {
      id: "thruput",
      name: "Thruput",
      status: "different",
      changes: [{ fact: "release", was: "1", now: "`@somebody` |\n# x" }],
      errors: ["@everyone"],
      coming: [],
      facts: {},
    },
  ]);
  expect(written.split("\n")).toHaveLength(3);
  // Outside code spans, where GitHub would read it.
  expect(written.replace(/`[^`]*`/g, "")).not.toContain("@");
  expect(written.split("\n")[2]!.split("|")).toHaveLength(5);
});

describe("answers", () => {
  const answering = (body: unknown, status = 200) =>
    net(() => Promise.resolve(Response.json(body, { status })), 0, 1000);

  test("a server that says later is not heard as no", async () => {
    const later = { jsonrpc: "2.0", error: { code: -32005, message: "slow" } };
    const failure = (answer: ReturnType<typeof answering>) =>
      answer.rpc("u", "m").catch((error: unknown) => error);
    expect(await failure(answering(later))).toBeInstanceOf(Unread);
    expect(await failure(answering({}, 503))).toBeInstanceOf(Unread);
  });

  test("a refused rehearsal is a change, a refused read is not", async () => {
    const no = { jsonrpc: "2.0", error: { code: 3, message: "reverted" } };
    const refused = () => answering(no).rpc<never>("u", "m");
    expect(await refused().catch((error: unknown) => error)).toBeInstanceOf(
      Refused,
    );
    const read = new Reader();
    await read.rehearse("payment", async () => ({ payment: await refused() }));
    await read.facts("limits", async () => ({ limits: await refused() }));
    expect(read.reading.facts).toEqual({ payment: "refused: m: reverted" });
    expect(read.reading.errors).toEqual(["limits: m: reverted"]);
  });
});

test("the rehearsals build what the networks build", () => {
  // Checked against `cast create2` and the selector that every Starknet token has.
  expect(selector("transfer")).toBe(
    "0x83afd3f4caedc6eebf44246fe54e38c95e3179a5ec9ea81740eca5b482d12e",
  );
  expect(depositRehearsal().address).toBe(
    "0xdc60e2e1ca75a48495fd14d9be29f651aef2528a",
  );
});

describe("validators of Stellar", () => {
  const LATEST = 6_548_300;
  const keys = [1, 2, 3].map((n) => Buffer.alloc(32, n));
  const believed: Believed = {
    protocol: 30,
    quorum: 2,
    validators: keys.map((k) => StrKey.encodeEd25519PublicKey(k)).reverse(),
  };
  const word = (n: number) => Buffer.from([n >>> 24, n >>> 16, n >>> 8, n]);

  /** An archive whose one record has one set of validators, and an RPC beside it. */
  async function reading(threshold: number, set: Buffer[], protocol = 30) {
    const record = Buffer.concat([
      ...[0, 1, threshold, set.length].map(word),
      ...set.flatMap((key) => [word(0), key]),
      // No groups, then the ledger without messages.
      ...[0, archived(LATEST), 0].map(word),
    ]);
    const file = gzipSync(
      Buffer.concat([word((0x80000000 | record.length) >>> 0), record]),
    );
    const read = new Reader();
    const result = { sequence: LATEST, protocolVersion: protocol };
    const answers = net(
      (url) =>
        Promise.resolve(
          url === "rpc"
            ? Response.json({ jsonrpc: "2.0", result })
            : new Response(new Uint8Array(file)),
        ),
      0,
      1000,
    );
    await validators(read, answers, { rpc: "rpc", archive: "a" }, believed);
    expect(read.reading.errors).toEqual([]);
    return read.reading.facts["client on Thruput"];
  }

  test("the client on Thruput is compared with what they say", async () => {
    expect(await reading(2, keys)).toBe("made for these");
    expect(await reading(3, keys)).toBe("made for other values: quorum");
    expect(await reading(2, keys, 31)).toBe("made for other values: protocol");
    const moved = [...keys.slice(1), Buffer.alloc(32, 4)];
    expect(await reading(2, moved)).toBe("made for other values: validators");
  });
});
