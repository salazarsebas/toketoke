/**
 * A deposit until tokens arrive and a withdrawal until bitcoin arrives: a
 * regtest node, a database, the server and the guardians, on Stellar testnet.
 * E2E_KEEP=1 reuses the deployment of the last run.
 */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import { type Fixture, fixture } from "./lib/fixture.ts";
import * as user from "./lib/user.ts";

let f: Fixture;
beforeAll(async () => {
  f = await fixture();
}, 900_000);
afterAll(() => f?.stop());
afterEach(() => f.checkBooks());

test("a deposit until tokens arrive", async () => {
  const d = await f.deposit(1_000_000n);
  await user.until(d.id, "completed", f.mine);
  // 0.10% of the deposit.
  expect(await f.tokens()).toBe(999_000n);
});

test("a withdrawal until bitcoin arrives", async () => {
  const before = await f.tokens();
  const w = await f.withdraw(400_000n);
  await user.until(w.id, "completed", f.mine, 450);
  // The fee is at least 500 sats.
  expect(await f.received(w.recipient)).toBe(399_500n);
  expect(await f.tokens()).toBe(before - 400_000n);
});
