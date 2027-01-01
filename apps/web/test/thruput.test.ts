/* eslint-disable @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-member-access -- answers are checked against the schema, and settings are mangled on purpose */
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { kNativeTokenDivisibility } from "@thruputchain/protocol";
import { Ajv2020 } from "ajv/dist/2020.js";
import { parse } from "yaml";

import {
  burn,
  lock,
  overview,
  THRUPUT,
  thruputFaults,
} from "../mock/thruput.ts";
import { pin } from "../src/lib/thruput/pin.ts";
import { fee } from "../src/lib/thruput/rules.ts";
import { differs } from "../src/lib/thruput/server.ts";
import { lockCall } from "../src/lib/thruput/stellar.ts";

const file = (path: string) =>
  readFileSync(new URL(`../../../${path}`, import.meta.url), "utf8");
const spec = parse(file("docs/api/openapi.yaml"));
const ajv = new Ajv2020({ strict: false, validateFormats: false });
ajv.addSchema({ $id: "api", components: spec.components });
const check = (schema: string, value: unknown) => {
  const validate = ajv.getSchema(`api#/components/schemas/${schema}`)!;
  void validate(value);
  expect(validate.errors ?? []).toEqual([]);
};

test("what the mock says about Thruput fits the contract", () => {
  for (const status of ["open", "stopped", "unavailable"] as const)
    check("Thruput", overview({ ...thruputFaults(), status }));
  for (const state of ["proving", "completed"] as const)
    check(
      "ThruputLock",
      lock("ab".repeat(32), { ...thruputFaults(), lock: state }, "G", "Z"),
    );
  for (const state of ["authorizing", "on_hold", "completed"] as const)
    check(
      "ThruputBurn",
      burn(3, { ...thruputFaults(), burn: state }, "Z", "G"),
    );
});

test("a deployment without Thruput has no page", () => {
  expect(pin(undefined)).toBeNull();
});

test("a part that misses something stops the build", () => {
  expect(pin(THRUPUT)?.escrow).toBe(THRUPUT.contracts.escrow);
  for (const broken of [
    { ...THRUPUT, bridge: "" },
    { ...THRUPUT, contracts: { ...THRUPUT.contracts, escrow: undefined } },
    { ...THRUPUT, rules: { ...THRUPUT.rules, fee_ceiling: undefined } },
    { ...THRUPUT, rpc: "javascript:alert(1)" },
    { ...THRUPUT, deposits: { bridge: {} } },
  ])
    expect(() => pin(broken)).toThrow("deployment: thruput.");
});

test("a server that names other contracts is noticed", () => {
  const pinned = pin(THRUPUT)!;
  const served = {
    contracts: {
      escrow: pinned.escrow,
      token: pinned.token,
      operators: pinned.operators,
      cosigners: pinned.cosigners,
      network: pinned.network,
      bridge: pinned.bridgeAddress,
      client: pinned.client,
    },
  };
  expect(differs(pinned, served as never)).toBe(false);
  for (const name of Object.keys(served.contracts))
    expect(
      differs(pinned, {
        contracts: { ...served.contracts, [name]: "other" },
      } as never),
    ).toBe(true);
});

test("the fee is the escrow's: a share, and never less than the smallest", () => {
  expect(fee(50_000_000n, 100_000n, 1000n)).toBe(100_000n);
  expect(fee(5_000_000_000n, 100_000n, 1000n)).toBe(5_000_000n);
});

// Made with soroban-sdk 30.1.0: sha256 of `owner.to_xdr(env)` and a salt of 32 sevens.
test("the lock id is the one the escrow will return", async () => {
  for (const [owner, id] of [
    [
      "GDKXE2OZMJIPOSLNA6N6F2BVCI3O777I2OOC4BV7VOYUEHYX7RTRYA7Y",
      "cb1c9e206dff8c85d8dc3f7a15df67a61582e3ac740c88d8f84e6086fb3f4845",
    ],
    [
      "CAAQCAIBAEAQCAIBAEAQCAIBAEAQCAIBAEAQCAIBAEAQCAIBAEAQC526",
      "37660b4e68343037d1058e0220ae10e18ea1a000781a3dda32ccecf81ab6f5af",
    ],
  ] as const) {
    const call = await lockCall({
      owner,
      units: 1n,
      recipient: new Uint8Array(32),
      maxFee: 1n,
      salt: new Uint8Array(32).fill(7),
    });
    expect(call.id).toBe(id);
  }
});

test("the bridge's calls are the relay's", () => {
  const copy = file("apps/web/src/lib/thruput/bridge.ts");
  expect(copy.slice(copy.indexOf("// Generated from"))).toBe(
    file("thruput/relay/src/bindings/bridge.ts"),
  );
});

test("the calls that pay for storage are the relay's", () => {
  const copy = file("apps/web/src/lib/thruput/paying.ts");
  expect(copy.slice(copy.indexOf("/**"))).toBe(
    file("thruput/relay/src/paying.ts"),
  );
});

// The page writes amounts of the coin with seven decimals.
test("Thruput's coin has seven decimals", () => {
  expect(kNativeTokenDivisibility).toBe((10n ** 7n) as never);
});
