/* eslint-disable @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-member-access -- the answers are checked against the schema instead */
import { expect, test } from "bun:test";
// The mock answers in the shapes of the API's description, and the reference is built from it.
import { readFileSync } from "node:fs";

import { Ajv2020 } from "ajv/dist/2020.js";
import { parse } from "yaml";

import {
  ASSETS,
  assets,
  BTC,
  create,
  noFaults,
  quote,
  REFUND,
  reserves,
  routes,
  sats,
  seed,
  status,
  USER,
  XLM,
} from "../mock/data.ts";
import { reference } from "../src/lib/openapi.ts";

const file = new URL("../../../docs/api/openapi.yaml", import.meta.url);
const spec = parse(readFileSync(file, "utf8"));
const ajv = new Ajv2020({ strict: false, validateFormats: false });
ajv.addSchema({ $id: "api", components: spec.components });
const check = (schema: string, value: unknown) => {
  const validate = ajv.getSchema(`api#/components/schemas/${schema}`)!;
  void validate(value);
  expect(validate.errors ?? []).toEqual([]);
};

test("what the mock says fits the contract", async () => {
  const request = {
    asset: "btc",
    source_chain: BTC,
    destination_chain: XLM,
    amount: sats(100_000),
    recipient: USER,
    refund_address: REFUND,
  };
  check("NetworkStatus", status(noFaults()));
  assets().forEach((a) => check("Asset", a));
  routes(noFaults()).forEach((r) => check("Route", r));
  reserves(noFaults()).forEach((r) => check("Reserve", r));
  check("Quote", quote(request));
  check("TransferDetail", await create(request, noFaults()));
});

test("the reference lists every endpoint", () => {
  const found = reference(file.pathname);
  expect(found.operations.map((o) => o.path).sort()).toEqual(
    expect.arrayContaining(Object.keys(spec.paths)),
  );
  expect(found.schemas.length).toBe(
    Object.keys(spec.components.schemas).length,
  );
});

test("what the mock says about every network fits the contract", async () => {
  for (const t of await seed())
    if (t.asset === "btc" && t.direction === "withdrawal")
      check("TransferDetail", { ...t, next_action: null });
  for (const asset of ASSETS)
    check(
      "Quote",
      quote({
        asset,
        source_chain: XLM,
        destination_chain: routes(noFaults()).find(
          (r) => r.asset === asset && r.direction === "withdrawal",
        )!.destination_chain,
        amount: { units: "1000000000", decimals: 7 },
      }),
    );
});
