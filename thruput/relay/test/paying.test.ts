import { expect, test } from "bun:test";

import { addressFromHex, gasAmount } from "@thruputchain/client";
import { ERC20 } from "@thruputchain/client/contracts";
import { NATIVE_TOKEN_ADDRESS } from "@thruputchain/protocol";

import { Bridge } from "../src/bindings/bridge.ts";
import { paying } from "../src/paying.ts";

test("a call comes between the allowance for it and the end of that", () => {
  const bridge = addressFromHex(`0x${"b1".repeat(32)}`);
  const burn = Bridge.v0_1.burn.invocation(bridge, gasAmount(5n), {
    units: 20_000_000n,
    recipient: { kind: 0n, key: new Uint8Array(32) as never },
  });
  const [allow, call, end] = paying(bridge, 26_000n, burn);
  expect(call).toBe(burn);
  for (const { invoked_address } of [allow, end])
    expect(invoked_address).toEqual(NATIVE_TOKEN_ADDRESS);
  const { adjustAllowance, deleteAllowance } = ERC20.v0_1;
  expect(adjustAllowance.decodeArgs(allow.calldata)).toEqual({
    spender: bridge,
    difference: 26_000n,
  });
  expect(deleteAllowance.decodeArgs(end.calldata)).toEqual({ spender: bridge });
});
