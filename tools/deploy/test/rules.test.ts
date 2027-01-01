import { describe, expect, test } from "bun:test";

import { checkRules, NETWORKS, type RouteRules } from "../src/config.ts";

describe("rules of a route", () => {
  test("those of every network fit together", () => {
    for (const { rules, lastAddress } of NETWORKS)
      expect(() => checkRules(rules, lastAddress)).not.toThrow();
  });

  test("a payout on Solana always covers the rent of a new account", () => {
    const { rules } = NETWORKS.find((n) => n.asset === "sol")!;
    const rentInUnits = 8_909n;
    expect(rules.minimum).toBeGreaterThanOrEqual(rentInUnits);
  });

  const { rules, lastAddress } = NETWORKS[0];
  const bad: [string, Partial<RouteRules>][] = [
    ["a fee that eats the smallest deposit", { fee_ceiling: rules.minimum }],
    ["a fee above the ceiling", { fee_min_in: rules.fee_ceiling + 1n }],
    ["no fee for a withdrawal", { fee_min_out: 0n }],
    ["parts below the minimum", { maximum: 2n * rules.minimum - 1n }],
    ["a transfer the bucket never holds", { burst: rules.maximum - 1n }],
    ["more than a counter holds", { burst: 2n ** 63n }],
    ["a bucket that never refills", { per_day: 0n }],
  ];
  test.each(bad)("refuses %s", (_, change) => {
    expect(() => checkRules({ ...rules, ...change }, lastAddress)).toThrow();
  });
});
