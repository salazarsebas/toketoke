import { afterAll, expect, test } from "bun:test";

import { Address, nativeToScVal, xdr } from "@stellar/stellar-sdk";

import { outputScript, withdrawalRequest } from "../src/index.ts";
import { cases } from "./cases.ts";
import { BRIDGE, REFUND, USER } from "./fixtures.ts";
import { start } from "./mock.ts";

const api = await start();
afterAll(api.stop);
for (const [name, run] of cases(api.url)) test(name, run, 20_000);

test("the arguments are the XDR that the Stellar SDK builds", async () => {
  const salt = "07".repeat(32);
  const call = await withdrawalRequest({
    bridge: BRIDGE,
    owner: USER,
    units: 15000n,
    recipient: REFUND,
    salt,
  });
  const expected = [
    new Address(USER).toScVal(),
    xdr.ScVal.scvBytes(Buffer.from(salt, "hex")),
    nativeToScVal(15000n, { type: "i64" }),
    xdr.ScVal.scvBytes(Buffer.from(outputScript(REFUND))),
  ];
  expect(call.arguments.map((a) => a.value)).toEqual(
    expected.map((v) => v.toXDR("base64")),
  );
});
