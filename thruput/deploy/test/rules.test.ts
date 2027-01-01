import { expect, test } from "bun:test";

import { assetId } from "../src/asset.ts";
import { misfits, RULES, type Sides } from "../src/rules.ts";

const good: Sides = {
  bridge: {
    address: "bridge",
    client: "client",
    escrow: "escrow",
    unpayable: ["a", "b", "c"],
    minimum: RULES.minimum,
    maximum: RULES.maximum,
    burst: RULES.burst,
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
