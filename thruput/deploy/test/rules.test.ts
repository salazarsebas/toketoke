import { expect, test } from "bun:test";

import { assetId } from "../src/asset.ts";
import { misfits, reset, RULES, type Sides, SMALLEST } from "../src/rules.ts";

const good: Sides = {
  bridge: {
    address: "bridge",
    client: "client",
    escrow: "escrow",
    unpayable: ["a", "b", "c"],
    minimum: RULES.minimum,
    maximum: RULES.maximum,
    burst: RULES.burst,
    ceiling: RULES.ceiling,
    smallest: SMALLEST,
  },
  escrow: {
    address: "escrow",
    thruput: "bridge",
    network: "network",
    asset: "asset",
    token: "c",
    operators: "a",
    cosigners: "b",
    minimum: RULES.minimum,
    maximum: RULES.maximum,
    burst: RULES.burst,
    ceiling: RULES.ceiling,
    fee_ceiling: RULES.fee_ceiling,
  },
  network: "network",
  client: "client",
  asset: "asset",
};

test("our own rules fit together", () => {
  expect(misfits(good)).toEqual([]);
});

test("everything that does not fit is found, and only that", () => {
  const wrong: [Partial<Sides["bridge"]>, Partial<Sides["escrow"]>, string][] =
    [
      [{ client: "x" }, {}, "another client"],
      [{ escrow: "x" }, {}, "another escrow"],
      [{}, { thruput: "x" }, "another bridge"],
      [{}, { network: "x" }, "another network"],
      [{}, { asset: "x" }, "another asset"],
      [{ unpayable: ["a", "b"] }, {}, "never pays"],
      [{ unpayable: ["a", "b", "d"] }, {}, "never pays"],
      [{ minimum: RULES.fee_ceiling }, {}, "less than its fee"],
      [{}, { burst: RULES.maximum - 1n }, "never be released"],
      [{ maximum: RULES.maximum + 1n }, {}, "larger than any lock"],
      [{ burst: RULES.maximum - 1n }, {}, "never be paid on Thruput"],
      [{ ceiling: RULES.ceiling - 1n }, {}, "more could be locked"],
      // The largest fee taken off the smallest lock.
      [{ smallest: SMALLEST + 1n }, {}, "less than an address may hold"],
    ];
  for (const [bridge, escrow, what] of wrong) {
    const found = misfits({
      ...good,
      bridge: { ...good.bridge, ...bridge },
      escrow: { ...good.escrow, ...escrow },
    });
    expect(found).toHaveLength(1);
    expect(found[0]).toContain(what);
  }
});

test("a run does not go on over a reset", () => {
  const start = {
    stellar: 1000,
    since: "1798000000",
    thruput: "500",
    network: "a",
  };
  const now = {
    stellar: 1000,
    closed: start.since,
    thruput: 500n,
    network: "a",
  };
  expect(reset(start, now)).toBeUndefined();
  expect(reset(start, { ...now, stellar: 9000 })).toBeUndefined();
  for (const changed of [
    { stellar: 999, closed: undefined },
    // The new network is longer than the old one was.
    { stellar: 9000, closed: "1799000000" },
    { stellar: 9000, closed: undefined },
  ])
    expect(reset(start, { ...now, ...changed })).toContain("Stellar");
  for (const changed of [{ network: "b" }, { thruput: 499n }])
    expect(reset(start, { ...now, ...changed })).toContain("Thruput");
});

test("the asset has the id that guardians sign", () => {
  // The deployment of 31 December 2026 on Futurenet. A test in crates/chains has the same one.
  const network =
    "b611daaded4a4533a1c92198ebb8815ad11997d8b2dad41e73689c1a9cf5f778";
  const bridge =
    "e75233f60214d045a163a6a6aa2e429c7c11224b8fb694b035016f3852ba59c7";
  const id = assetId(Buffer.from(network, "hex"), Buffer.from(bridge, "hex"));
  expect(id.toString("hex")).toBe(
    "03e1b56fa8e0a3475aedef1c335b1805750af964b61c78a58b95c191cd65d666",
  );
});
