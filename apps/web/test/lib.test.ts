import { describe, expect, test } from "bun:test";

import { BRIDGE, OTHER, REFUND, USER } from "../mock/data.ts";
import { fixed, sats, short, span, when } from "../src/lib/format.ts";
import { labCommands } from "../src/lib/lab.ts";
import { rescueFile, rescueKey } from "../src/lib/rescue.ts";
import { kind } from "../src/lib/search.ts";
import { canCancel, describe as words, steps } from "../src/lib/states.ts";
import { judge } from "../src/lib/token.ts";
import {
  bitcoinProblem,
  looksSecret,
  readAmount,
  stellarProblem,
} from "../src/lib/validate.ts";

const amount = (units: bigint, decimals = 8) => ({ units, decimals });

describe("amounts and times", () => {
  test("all decimals are shown", () => {
    expect(fixed(amount(25_000_000n))).toBe("0.25000000");
    expect(fixed(amount(-5n, 7))).toBe("-0.0000005");
    expect(sats(amount(5n, 7))).toBe(50n);
  });
  test("times are UTC", () => {
    expect(when("2026-12-31T06:05:00Z")).toBe("31 Dec 2026, 06:05 UTC");
    expect(when("nonsense")).toBe("unknown time");
    expect(span(1)).toBe("1 second");
    expect(span(1800)).toBe("30 minutes");
    expect(short("abcdefghijklmnop", 3)).toBe("abc…nop");
  });
  test("a typed amount is checked against the limits", () => {
    const limits = {
      status: "open" as const,
      minimum: amount(5000n),
      maximum: amount(300_000_000n),
      available: amount(100_000_000n),
    };
    // A closed direction has nothing to give, and says so in another place.
    const closed = {
      ...limits,
      status: "paused" as const,
      available: amount(0n),
    };
    expect(readAmount("0.001", 8, "BTC", closed)).toEqual(amount(100_000n));
    expect(readAmount("0,001", 8, "BTC", limits)).toEqual(amount(100_000n));
    for (const bad of [
      "",
      "-1",
      "1e3",
      "0.000000001",
      "0",
      "0.00000001",
      "4",
      "2",
    ])
      expect(typeof readAmount(bad, 8, "BTC", limits)).toBe("string");
    expect(readAmount("2", 8, "BTC", limits)).toBe(
      "Only 1.00000000 BTC can move right now. Send less, or wait.",
    );
    // Less than one transfer: to send less would not help.
    const dry = { ...limits, available: amount(4999n) };
    expect(readAmount("0.001", 8, "BTC", dry)).toBe(
      "No BTC can move right now. Try again later.",
    );
  });
});

describe("addresses", () => {
  test("Stellar", () => {
    expect(stellarProblem(USER)).toBe("");
    expect(stellarProblem(BRIDGE)).toBe("");
    expect(
      stellarProblem(`${USER.slice(0, -1)}${USER.endsWith("A") ? "B" : "A"}`),
    ).toContain("typing mistake");
    expect(stellarProblem(REFUND)).toContain("Bitcoin");
    expect(stellarProblem("GABC")).toContain("56");
  });
  test("Bitcoin", () => {
    expect(bitcoinProblem(REFUND, true)).toBe("");
    expect(bitcoinProblem(REFUND.toUpperCase())).toBe("");
    expect(bitcoinProblem(REFUND.toUpperCase(), true)).not.toBe("");
    expect(bitcoinProblem(`${REFUND.slice(0, -1)}q`)).not.toBe("");
    expect(
      bitcoinProblem("bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"),
    ).toContain("mainnet");
    expect(bitcoinProblem(USER)).toContain("Stellar");
  });
  test("secrets are noticed", () => {
    expect(looksSecret(`S${"A".repeat(55)}`)).toBe(true);
    expect(looksSecret(rescueKey().wif)).toBe(true);
    expect(
      looksSecret(
        "one two three four five six seven eight nine ten eleven twelve",
      ),
    ).toBe(true);
    expect(looksSecret(USER)).toBe(false);
  });
  test("search knows what it got", () => {
    expect(kind("tr_0123456789abcdef")).toBe("id");
    expect(kind("ab".repeat(32))).toBe("hash");
    expect(kind(USER)).toBe("address");
    expect(kind(REFUND)).toBe("address");
    expect(kind("hello")).toBeNull();
  });
});

test("a rescue key matches the published example for the private key 1", () => {
  const one = new Uint8Array(32);
  one[31] = 1;
  const key = rescueKey(one);
  expect(key.address).toBe(REFUND);
  expect(key.wif).toBe("cMahea7zqjxrtgAbB7LSGbcQUr1uX1ojuat9jZodMN87JcbXMTcA"); // gitleaks:allow
  expect(rescueFile(key, 4320)).toContain(key.wif);
  expect(rescueKey().address).not.toBe(rescueKey().address);
});

describe("the two Bitcoin chains", () => {
  const regtest = "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080";
  test("each refuses the addresses of the other", () => {
    expect(bitcoinProblem(REFUND, true, "signet")).toBe("");
    expect(bitcoinProblem(regtest, true, "regtest")).toBe("");
    expect(bitcoinProblem(regtest, true, "signet")).toContain("tb1");
    expect(bitcoinProblem(REFUND, true, "regtest")).toContain("bcrt1");
  });
  test("the lab commands pay that address and mine", () => {
    const { pay, mine } = labCommands(regtest, "0.00100000");
    expect(pay).toContain(`sendtoaddress ${regtest} 0.00100000'`);
    expect(mine).toContain("-generate 6'");
  });
});

describe("states", () => {
  const statuses = [
    "awaiting_funds",
    "confirming",
    "authorizing",
    "settling",
    "action_required",
    "on_hold",
    "refunding",
    "completed",
    "refunded",
    "expired",
  ] as const;
  test("every status of both directions has words, and only completed says done", () => {
    for (const direction of ["deposit", "withdrawal"] as const)
      for (const status of statuses) {
        const w = words({ direction, status, step: null, reason: null });
        for (const text of [w.title, w.where, w.next, w.can])
          expect(text.length).toBeGreaterThan(5);
        expect(w.title.startsWith("Done")).toBe(status === "completed");
      }
  });
  test("no two steps of a transfer have the same title", () => {
    const steps = {
      deposit: [
        ["confirming", "seen"],
        ["confirming", "confirming"],
        ["authorizing", "attesting"],
        ["settling", "issuing"],
      ],
      withdrawal: [
        ["authorizing", "requested"],
        ["authorizing", "approved"],
        ["authorizing", "signing"],
        ["settling", "broadcast"],
        ["settling", "confirming"],
      ],
    } as const;
    for (const direction of ["deposit", "withdrawal"] as const) {
      const titles = steps[direction].map(
        ([status, step]) =>
          words({ direction, status, step, reason: null }).title,
      );
      expect(new Set(titles).size).toBe(titles.length);
    }
  });
  const names = { symbol: "ETH", token: "tkETH", network: "Ethereum Sepolia" };
  const way = (
    direction: "deposit" | "withdrawal",
    status: "completed" | "on_hold" | "authorizing",
  ) =>
    steps(
      {
        direction,
        status,
        step: null,
        reason: null,
        asset: "eth",
        source_transaction: {},
      },
      names,
    ).map((s) => `${s.status}:${s.at}`);
  test("the steps are the ones the API names", () => {
    expect(way("withdrawal", "authorizing")).toEqual([
      "awaiting_funds:done",
      "authorizing:now",
      "settling:later",
      "completed:later",
    ]);
    expect(way("deposit", "on_hold")[2]).toBe("authorizing:now");
    expect(way("deposit", "completed").every((s) => s.endsWith("done"))).toBe(
      true,
    );
  });
  test("a vault offers a way back to a deposit, and none to a withdrawal", () => {
    for (const direction of ["deposit", "withdrawal"] as const)
      for (const status of statuses) {
        const w = words({
          direction,
          status,
          step: null,
          reason: null,
          asset: "sol",
        });
        const said = Object.values(w).join(" ");
        expect(w.title.startsWith("Done")).toBe(status === "completed");
        expect(said).not.toMatch(/bitcoin/i);
        if (direction === "withdrawal" && !/^refund/.test(status))
          expect(said).not.toMatch(/take .* back|refund/i);
      }
    // Where the coins can still be at the deposit address.
    for (const status of ["confirming", "on_hold", "expired"] as const)
      expect(
        Object.values(
          words({
            direction: "deposit",
            status,
            step: null,
            reason: null,
            asset: "sol",
          }),
        ).join(" "),
      ).toContain("refund address");
    expect(
      words({
        direction: "deposit",
        status: "on_hold",
        step: null,
        reason: "below_minimum",
        asset: "eth",
      }).title,
    ).toBe("Below the minimum, waiting for more");
  });

  test("an unknown reason is named by its code", () => {
    expect(
      words({
        direction: "deposit",
        status: "on_hold",
        step: null,
        reason: "new_thing",
      }).next,
    ).toContain("new_thing");
  });
  test("cancel only before approval", () => {
    const t = {
      direction: "withdrawal",
      status: "authorizing",
      step: "requested",
      destination_transaction: null,
    } as const;
    expect(canCancel(t)).toBe(true);
    expect(canCancel({ ...t, step: "approved" })).toBe(false);
    expect(canCancel({ ...t, status: "on_hold", step: "signing" })).toBe(false);
    expect(canCancel({ ...t, direction: "deposit" })).toBe(false);
  });
});

test("only the issuer or the contract proves a token", () => {
  const ours = { code: "tkBTC", issuer: OTHER, contract: BRIDGE };
  expect(judge(`tkBTC:${OTHER}`, ours).ok).toBe(true);
  expect(judge(BRIDGE, ours).ok).toBe(true);
  expect(judge(`tkBTC-${USER}`, ours).text).toContain("different issuer");
  expect(judge("tkBTC", ours).ok).toBe(false);
  expect(judge(`USDC:${OTHER}`, ours).ok).toBe(false);
});
