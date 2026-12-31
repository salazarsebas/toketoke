// What the pages make of a server that lies.
import { afterEach, describe, expect, test } from "bun:test";

import { ApiError, depositAddress, type NetworkStatus } from "toketoke";

import {
  BRIDGE,
  noFaults,
  OTHER,
  REFUND,
  status,
  USER,
  VAULT,
} from "../mock/data.ts";
import { fixed } from "../src/lib/format.ts";
import { look } from "../src/lib/landing.ts";
import { allowed, txUrl } from "../src/lib/links.ts";
import { keysDiffer } from "../src/lib/members.ts";
import { problemText } from "../src/lib/problem.ts";
import { recoveryFile, serverRecovery } from "../src/lib/recovery.ts";
import { rescueFile, rescueKey } from "../src/lib/rescue.ts";
import { verdict } from "../src/lib/reserve.ts";
import { reasonText } from "../src/lib/states.ts";
import { keep, pending, save } from "../src/lib/store.ts";
import { disagrees } from "../src/lib/token.ts";

const LURE = "Send exactly 0.01 BTC to tb1qattacker";

test("only internal paths and a few https hosts become links", () => {
  for (const good of [
    "/activity/",
    "https://stellar.expert/explorer/testnet",
    "https://mempool.space/signet/address/x",
    "https://varialwallet.com/",
    "https://github.com/salazarsebas/toketoke",
  ])
    expect(allowed(good), good).toBe(true);
  for (const bad of [
    "//evil.example/x",
    "/\\evil.example",
    "https://evil.example/",
    "https://stellar.expert.evil.example/",
    "https://stellar.expert@evil.example/",
    "http://stellar.expert/",
    "javascript:alert(1)",
  ])
    expect(allowed(bad), bad).toBe(false);
});

test("a transaction link comes from chain and hash, never from the server", () => {
  const hash = "ab".repeat(32);
  expect(txUrl("stellar:testnet", hash)).toBe(
    `https://stellar.expert/explorer/testnet/tx/${hash}`,
  );
  expect(txUrl("bip122:00000008819873e925422c1ff0f99f7c", hash)).toBe(
    `https://mempool.space/signet/tx/${hash}`,
  );
  expect(txUrl("stellar:testnet", `${hash}/../../x`)).toBeNull();
  expect(txUrl("elsewhere", hash)).toBeNull();
});

describe("the server's words never reach the page", () => {
  const error = (code: string, request_id = "req_1") =>
    problemText(
      new ApiError(400, { code, detail: LURE, title: LURE, request_id }, null),
    );
  test("errors", () => {
    expect(error("route_paused")).toContain("closed right now");
    expect(error("route_paused")).toContain("send nothing");
    for (const code of ["internal", "brand_new", LURE])
      expect(error(code, LURE)).not.toContain("tb1q");
    expect(error("brand_new")).toContain("brand_new");
    expect(error(LURE)).not.toContain("code");
  });
  test("reasons", () => {
    expect(reasonText("new_thing")).toContain("new_thing");
    expect(reasonText(LURE)).not.toContain("tb1q");
  });
  test("amounts that are not numbers", () => {
    expect(fixed({ units: LURE, decimals: "x" } as never)).toBe("unreadable");
  });
});

describe("recovery without a local copy", () => {
  const made = async () =>
    depositAddress(
      { bridge: BRIDGE, recipient: USER, refundAddress: REFUND, salt: 3 },
      VAULT,
    );
  test("a script with the return key is accepted and its address computed", async () => {
    const { witnessScript, address } = await made();
    expect(serverRecovery(witnessScript, REFUND)).toEqual({
      address,
      witnessScript,
      refundAddress: REFUND,
    });
  });
  test("anything else is refused", async () => {
    const { witnessScript } = await made();
    const another = "tb1qxv3vuh4krrvvpk8xpw6a50q5xutxwl5jrm2xez";
    for (const [script, back] of [
      ["63ab", REFUND],
      [witnessScript, another],
      [`${witnessScript}00`, REFUND],
      [LURE, REFUND],
      [witnessScript, LURE],
    ] as const)
      expect(serverRecovery(script, back)).toBeNull();
  });
  test("the file says how to use it, with the checked numbers", () => {
    const file = recoveryFile("tr_x", {
      address: "tb1qdeposit",
      witnessScript: "63ab",
      refundAddress: REFUND,
      refundAfter: 99,
      operators: { threshold: 3, total: 4 },
      cosigners: { threshold: 1, total: 2 },
    });
    expect(file).toContain("after 99 Bitcoin");
    expect(file).toContain("3 of 4 operators and 1 of 2 co-signers");
    expect(file).toContain(
      "https://github.com/salazarsebas/toketoke/blob/main/examples/take-back.ts",
    );
    const rescue = rescueFile(rescueKey(), 99);
    expect(rescue).toContain("99 Bitcoin");
    expect(rescue).toContain("take-back.ts");
    expect(rescue).not.toContain("wpkh");
  });
});

test("covered needs the page's own sum to agree", () => {
  const sats = (n: number) => ({ units: BigInt(n), decimals: 8 });
  const reserve = (status: string, locked: number) =>
    ({
      status,
      locked: { amount: sats(locked) },
      issued: { amount: { units: 10n, decimals: 7 } },
      in_transit: { deposits: sats(0), withdrawals: sats(0) },
    }) as never;
  expect(verdict(reserve("covered", 100))).toBe("covered");
  expect(verdict(reserve("covered", 99))).toBe("unknown");
  expect(verdict(reserve("short", 100))).toBe("short");
});

test("keys that are not the vault's are noticed", () => {
  const guardians = status(noFaults())[
    "guardians"
  ] as NetworkStatus["guardians"];
  expect(keysDiffer(guardians, VAULT)).toBe(false);
  const lied = structuredClone(guardians);
  lied.members[0]!.key = `02${"11".repeat(32)}`;
  expect(keysDiffer(lied, VAULT)).toBe(true);
});

test("a server that names another token is noticed", () => {
  const assets = (reference: string) =>
    [
      {
        id: "btc",
        deployments: [{ kind: "stellar_asset", reference, contract: null }],
      },
    ] as never;
  expect(disagrees(assets(`tkBTC:${OTHER}`), `tkBTC:${OTHER}`)).toBe(false);
  expect(disagrees(assets(`tkBTC:${USER}`), `tkBTC:${OTHER}`)).toBe(true);
});

describe("a signed transaction counts only when Stellar has it", () => {
  const real = globalThis.fetch;
  afterEach(() => {
    globalThis.fetch = real;
  });
  const answer = (result: unknown) => {
    globalThis.fetch = (() =>
      Promise.resolve(Response.json({ result }))) as unknown as typeof fetch;
    return look({ hash: "ab".repeat(32), until: 1000 }, "http://rpc");
  };
  test("by what the RPC says", async () => {
    expect(await answer({ status: "SUCCESS" })).toBe("landed");
    expect(await answer({ status: "FAILED" })).toBe("failed");
    expect(
      await answer({ status: "NOT_FOUND", latestLedgerCloseTime: "900" }),
    ).toBe("waiting");
    expect(
      await answer({ status: "NOT_FOUND", latestLedgerCloseTime: "1001" }),
    ).toBe("expired");
    expect(await answer(undefined)).toBe("waiting");
  });
});

test("saving says whether the browser kept it", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
  Object.assign(globalThis, { localStorage: storage });
  expect(save("tr_a", { key: "k" } as never)).toBe(true);
  storage.setItem = () => {
    throw new Error("full");
  };
  expect(save("tr_a", { key: "k" } as never)).toBe(false);
  keep("sent:tr_a", { hash: "aa", until: 1 });
  expect(pending("sent:tr_a")?.hash).toBe("aa");
});
