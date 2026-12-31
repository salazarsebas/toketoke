/** What happens to the running bridge: crashes, a second server, a stolen key, a slow chain. */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import {
  Address,
  Keypair,
  Operation,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk";

import { Keys } from "../../tools/deploy/src/keys.ts";
import { load } from "../../tools/deploy/src/wasm.ts";
import { chain, type Fixture, fixture } from "../e2e/lib/fixture.ts";
import { inclusion } from "../e2e/lib/proof.ts";
import { SERVER, server } from "../e2e/lib/stack.ts";
import * as user from "../e2e/lib/user.ts";

const SATS = 1_000_000n;
const OUT = 400_000n;
const PAID = OUT - 500n;

let f: Fixture;
beforeAll(async () => {
  f = await fixture({
    env: { BITCOIN_FEE_RATE: "1", BITCOIN_FEE_RATE_MAX: "40" },
  });
  // Enough for every withdrawal below.
  const d = await f.deposit(10n * SATS);
  await user.until(d.id, "completed", f.mine, 600);
}, 1_500_000);
afterAll(() => f?.stop());
afterEach(() => f.checkBooks());

const wait = async (rounds: number) => {
  for (let i = 0; i < rounds; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
};

const bridge = (fn: string, args: xdr.ScVal[]) =>
  Operation.invokeContractFunction({
    contract: f.deployment.contracts.bridge,
    function: fn,
    args,
  });

const keys = () => new Keys("lab");

/** Five of the seven operators, as the council asks. */
async function council(fn: string, args: xdr.ScVal[] = []) {
  const five = [1, 2, 3, 4, 5].map((i) =>
    keys().stellar(`operator-${i}.stellar`),
  );
  const account = keys().stellar("council").publicKey();
  await chain.send(fn, bridge(fn, args), five, undefined, account);
}

const newRecipient = () =>
  f.bitcoin.wallet<string>("getnewaddress", ["", "bech32"]);

test("server and guardians killed again and again pay a withdrawal once", async () => {
  const before = await f.tokens();
  const w = await f.withdraw(OUT);
  let seen = "";
  await user.until(
    w.id,
    "completed",
    async () => {
      const now = await user.transfer(w.id);
      const step = `${now.status} ${now.step}`;
      if (step !== seen) {
        seen = step;
        await f.api.kill();
        await f.watch.stopAll();
        await f.api.start();
        f.watch.startAll();
      }
      // Once more in the middle of whatever it was doing.
      await Bun.sleep(1500);
      await f.api.kill();
      await f.api.start();
      await f.mine();
    },
    900,
  );
  await wait(5);
  expect(await f.received(w.recipient)).toBe(PAID);
  expect(await f.tokens()).toBe(before - OUT);
});

test("two servers on one database pay each side once", async () => {
  const before = await f.tokens();
  const second = server(f.deployment, {
    bitcoinUrl: f.bitcoin.watchUrl,
    databaseUrl: f.database.url,
    name: "second",
    env: {
      BIND: "127.0.0.1:8092",
      BITCOIN_FEE_RATE: "1",
      BITCOIN_FEE_RATE_MAX: "40",
    },
  });
  await second.start();
  const d = await f.deposit(SATS);
  const w = await f.withdraw(OUT);
  await user.until(d.id, "completed", f.mine, 600);
  await user.until(w.id, "completed", f.mine, 600);
  await wait(5);
  await second.kill();
  expect(await f.received(w.recipient)).toBe(PAID);
  expect(await f.tokens()).toBe(before + SATS - SATS / 1000n - OUT);
});

test("a payout that the miners leave behind gets a higher fee and pays once", async () => {
  const w = await f.withdraw(OUT);
  const miner = await f.bitcoin.wallet<string>("getnewaddress");
  /** Blocks without any transaction: the payout stays behind. */
  const empty = () => f.bitcoin.node.call("generateblock", [miner, []]);
  const fees = async () => {
    const pool = await f.bitcoin.node.call<
      Record<string, { fees: { base: number } }>
    >("getrawmempool", [true]);
    return Object.values(pool).reduce(
      (sum, t) => sum + Math.round(t.fees.base * 1e8),
      0,
    );
  };
  let first = 0;
  let last = 0;
  for (let i = 0; i < 60 && !(first && last > first); i++) {
    await empty();
    await Bun.sleep(8000);
    last = await fees();
    first ||= last;
  }
  console.log(`fees in the mempool went from ${first} to ${last} sats`);
  expect(last).toBeGreaterThan(first);
  await user.until(w.id, "completed", f.mine, 600);
  expect(await f.received(w.recipient)).toBe(PAID);
});

test("the council takes a stolen relayer key out while a payout waits", async () => {
  await f.api.kill();
  const next = Keypair.random();
  await chain.fund(next.publicKey());
  const watchers = [
    ...Array.from({ length: 7 }, (_, i) => `operator-${i + 1}`),
    ...Array.from({ length: 3 }, (_, i) => `cosigner-${i + 1}`),
  ].map((name) =>
    new Address(keys().stellar(`${name}.stellar`).publicKey()).toScVal(),
  );
  await council("appoint", [
    new Address(next.publicKey()).toScVal(),
    xdr.ScVal.scvVec(watchers),
  ]);
  await f.api.start();

  // The server still holds the old key.
  const w = await f.withdraw(OUT);
  await wait(15);
  expect(await f.received(w.recipient)).toBe(0n);
  console.log("with the old key:", (await user.transfer(w.id)).status);

  await f.api.kill();
  const replaced = server(f.deployment, {
    bitcoinUrl: f.bitcoin.watchUrl,
    databaseUrl: f.database.url,
    name: "replaced",
    env: { RELAYER_SECRET: next.secret(), BITCOIN_FEE_RATE: "1" },
  });
  await replaced.start();
  try {
    await user.until(w.id, "completed", f.mine, 600);
    await wait(3);
    expect(await f.received(w.recipient)).toBe(PAID);
  } finally {
    await replaced.kill();
    // Back to the key the other tests use.
    const old = new Address(keys().stellar("relayer").publicKey()).toScVal();
    await council("appoint", [old, xdr.ScVal.scvVec(watchers)]);
    await f.api.start();
  }
});

test("ten withdrawals at once are batched, each paid once", async () => {
  // Without guardians nothing is approved, so all ten wait together.
  await f.watch.stopAll();
  const before = await f.tokens();
  const all: { id: string; recipient: string }[] = [];
  for (let i = 0; i < 10; i++) all.push(await f.withdraw(100_000n));
  f.watch.startAll();
  const done = [];
  for (const w of all)
    done.push(await user.until(w.id, "completed", f.mine, 900));
  await wait(3);
  for (const w of all) expect(await f.received(w.recipient)).toBe(99_500n);
  expect(await f.tokens()).toBe(before - 1_000_000n);
  const payouts = done.map(
    (t) =>
      (t as unknown as { destination_transaction: { hash: string } })
        .destination_transaction?.hash,
  );
  console.log("payout transactions:", new Set(payouts).size);
  // How many wait together is the server's choice; they are batched at all.
  expect(new Set(payouts).size).toBeLessThan(10);
});

test("ten deposits at once are ten credits", async () => {
  const before = await f.tokens();
  const all = [];
  for (let i = 0; i < 10; i++) all.push(await f.deposit(100_000n));
  for (const d of all) await user.until(d.id, "completed", f.mine, 900);
  await wait(3);
  expect(await f.tokens()).toBe(before + 10n * 99_500n);
});

test("a refund called directly on Stellar is paid out by the bridge", async () => {
  const before = await f.tokens();
  // Without guardians nobody attests, so nothing is credited meanwhile.
  await f.watch.stopAll();
  const refund = await newRecipient();
  const asked = await user.deposit(f.holder.address, SATS, refund);
  const { deposit_address } = asked.next_action as {
    deposit_address: { address: string };
  };
  const txid = await f.bitcoin.wallet<string>("sendtoaddress", [
    deposit_address.address,
    Number(SATS) / 1e8,
  ]);
  await f.bitcoin.mine(3);
  const { rawTx, proof } = await inclusion(f.bitcoin.node, txid);
  type Work = {
    deposits: {
      txid: string;
      vout: number;
      terms: { version: number; to: string; salt: number; refund: string };
    }[];
  };
  let wanted: Work["deposits"][number] | undefined;
  for (let i = 0; i < 60; i++) {
    const work = (await (
      await fetch(`${SERVER}/relay/v1/work`)
    ).json()) as Work;
    wanted = work.deposits.find((d) => d.txid === txid);
    const tip = scValToNative(
      await chain.read(f.deployment.contracts.bitcoin_client, "tip"),
    ) as { height: number };
    if (wanted && tip.height >= proof.height + 2) break;
    await Bun.sleep(3000);
  }
  const wasm = load(process.env.E2E_WASM_DIR!);
  const args = wasm.bridge.args("refuse", {
    terms: {
      ...wanted!.terms,
      refund: Buffer.from(wanted!.terms.refund, "hex"),
    },
    raw_tx: rawTx,
    vout: wanted!.vout,
    proof,
  });
  await chain.send("refuse", bridge("refuse", args), [f.holder.key]);
  f.watch.startAll();
  await user.until(asked.id, "refunded", f.mine, 900);
  await wait(3);
  expect(await f.received(refund)).toBe(SATS);
  expect(await f.tokens()).toBe(before);
}, 1_500_000);
