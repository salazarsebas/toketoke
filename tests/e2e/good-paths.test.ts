/**
 * A deposit until tokens arrive and a withdrawal until bitcoin arrives: a
 * regtest node, a database, the server and the guardians, on Stellar testnet.
 * E2E_KEEP=1 reuses the deployment of the last run.
 */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import { countReserve } from "../../examples/count-reserve.ts";
import { esplora } from "./lib/esplora.ts";
import { type Fixture, fixture } from "./lib/fixture.ts";
import { SERVER } from "./lib/stack.ts";
import * as user from "./lib/user.ts";

let f: Fixture;
let explorer: ReturnType<typeof esplora>;
beforeAll(async () => {
  f = await fixture();
  explorer = esplora(f.bitcoin.node);
}, 900_000);
afterAll(async () => {
  await explorer?.stop();
  await f?.stop();
});
afterEach(() => f.checkBooks());

/** Counts the reserve like somebody who does not believe the server. */
const count = (api = SERVER) =>
  countReserve({
    bridge: f.deployment.contracts.bridge,
    api,
    rpc: f.deployment.stellar.rpc,
    horizon:
      process.env.STELLAR_HORIZON_URL ?? "https://horizon-testnet.stellar.org",
    bitcoin: explorer.url,
    passphrase: f.deployment.stellar.passphrase,
  });

test("a deposit until tokens arrive", async () => {
  const d = await f.deposit(1_000_000n);
  await user.until(d.id, "completed", f.mine);
  // 0.10% of the deposit.
  expect(await f.tokens()).toBe(999_000n);
});

test("a withdrawal until bitcoin arrives", async () => {
  const before = await f.tokens();
  const w = await f.withdraw(400_000n);
  // Covered at every moment: requested, burned, sent, in a block, final.
  const covered = async () => {
    await f.mine();
    expect(await count()).toMatchObject({ covered: true });
  };
  await user.until(w.id, "completed", covered, 450);
  // The fee is at least 500 sats.
  expect(await f.received(w.recipient)).toBe(399_500n);
  expect(await f.tokens()).toBe(before - 400_000n);
});

test("a server that lies can hide coins but not invent one", async () => {
  const honest = await count();
  expect(honest.locked).toBeGreaterThanOrEqual(honest.tokens);
  expect(honest.tokens).toBe(await f.supply());

  const miner = await f.bitcoin.wallet<string>("getnewaddress");
  await f.bitcoin.wallet("sendtoaddress", [miner, 5]);
  await f.bitcoin.mine(1);
  const real = (await (await fetch(`${SERVER}/v1/reserves`)).json()) as {
    data: { locked: { addresses: string[] } }[];
  };
  const listed = real.data[0]!.locked.addresses;
  let told = [...listed, miner];
  const liar = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch(request) {
      const { pathname } = new URL(request.url);
      return pathname === "/v1/reserves"
        ? Response.json({
            data: [{ asset: "btc", locked: { addresses: told } }],
          })
        : fetch(`${SERVER}${pathname}`);
    },
  });
  try {
    const url = `http://127.0.0.1:${liar.port}`;
    expect(await count(url)).toEqual(honest);
    told = [miner];
    expect(await count(url)).toMatchObject({ locked: 0n, covered: false });
  } finally {
    await liar.stop(true);
  }
});
