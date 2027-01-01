/** Guardians that restart, chains that change their mind, servers that lie or are down. */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import { Address, Operation, type xdr } from "@stellar/stellar-sdk";

import { Keys } from "../../tools/deploy/src/keys.ts";
import { chain, type Fixture, fixture } from "../e2e/lib/fixture.ts";
import { proxy } from "../e2e/lib/proxy.ts";
import * as user from "../e2e/lib/user.ts";

const SATS = 1_000_000n;
const net = SATS - SATS / 1000n;

const second = proxy(
  Number(process.env.E2E_PROXY_PORT ?? 8091),
  process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org",
);

let f: Fixture;
beforeAll(async () => {
  f = await fixture({ secondRpc: second.url });
}, 900_000);
afterAll(async () => {
  await f?.stop();
  await second.stop();
});
afterEach(() => {
  second.state.mode = "honest";
  return f.checkBooks();
});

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

test("guardians that restart in the middle of a payout sign it once", async () => {
  const d = await f.deposit(SATS);
  await user.until(d.id, "completed", f.mine);
  const w = await f.withdraw(400_000n);
  for (let round = 0; round < 3; round++) {
    await wait(2);
    await f.watch.stopAll();
    f.watch.startAll();
  }
  await user.until(w.id, "completed", f.mine, 600);
  expect(await f.received(w.recipient)).toBe(399_500n);
});

test("two deposits to one address are two credits, each once", async () => {
  const before = await f.tokens();
  const d = await f.deposit(SATS);
  await f.bitcoin.wallet("sendtoaddress", [d.address, Number(SATS) / 1e8]);
  await user.until(d.id, "completed", f.mine);
  for (let i = 0; i < 40 && (await f.tokens()) < before + 2n * net; i++)
    await wait(1);
  await wait(5);
  expect(await f.tokens()).toBe(before + 2n * net);
});

for (const mode of ["lies", "down"] as const) {
  test(`a guardian source that ${mode === "lies" ? "lies" : "is down"} stops signing, not the money`, async () => {
    const before = await f.tokens();
    second.state.mode = mode;
    const d = await f.deposit(SATS);
    await wait(15);
    expect(await f.tokens()).toBe(before);
    console.log(
      "with a bad source:",
      JSON.stringify(await user.transfer(d.id)).slice(0, 200),
    );
    expect(second.state.lied + second.state.refused).toBeGreaterThan(0);
    second.state.mode = "honest";
    await user.until(d.id, "completed", f.mine, 600);
    expect(await f.tokens()).toBe(before + net);
  });
}

test("a deposit that leaves the chain after it was attested mints nothing", async () => {
  const keys = new Keys("lab");
  const watcher = keys.stellar("operator-1.stellar");
  const by = new Address(watcher.publicKey()).toScVal();
  const before = await f.tokens();

  const refund = await f.bitcoin.wallet<string>("getnewaddress", [
    "",
    "bech32",
  ]);
  const asked = await user.deposit(f.holder.address, SATS, refund);
  const { deposit_address } = asked.next_action as {
    deposit_address: { address: string };
  };
  // After the address was given, because the server gives none while deposits are stopped.
  await chain.send("stop_credits", bridge("stop_credits", [by]), [watcher]);
  const coins = await f.bitcoin.wallet<
    { txid: string; vout: number; amount: number }[]
  >("listunspent", [101]);
  // A block reward, not one of the small coins that payments leave behind.
  const coin = coins.find((c) => c.amount >= 1)!;
  const spend = async (to: string, fee: number) => {
    const raw = await f.bitcoin.wallet("createrawtransaction", [
      [{ txid: coin.txid, vout: coin.vout, sequence: 0xfffffffd }],
      [{ [to]: Number((coin.amount - fee).toFixed(8)) }],
    ]);
    const signed = await f.bitcoin.wallet<{ hex: string }>(
      "signrawtransactionwithwallet",
      [raw],
    );
    return f.bitcoin.wallet("sendrawtransaction", [signed.hex, 0]);
  };
  await spend(deposit_address.address, 0.0001);
  await f.mine();
  const block = await f.bitcoin.node.call<string>("getbestblockhash");
  // Time for three confirmations and the signatures of the operators.
  await wait(12);

  await f.bitcoin.node.call("invalidateblock", [block]);
  await spend(await f.bitcoin.wallet<string>("getnewaddress"), 0.001);
  // The other branch has to be longer than the one the light client knows.
  await f.bitcoin.mine(20);
  await wait(10);

  const keys5 = [1, 2, 3, 4, 5].map((i) =>
    keys.stellar(`operator-${i}.stellar`),
  );
  const account = keys.stellar("council").publicKey();
  await chain.send(
    "resume_credits",
    bridge("resume_credits", []),
    keys5,
    undefined,
    account,
  );
  await wait(15);
  expect(await f.tokens()).toBe(before);
  const found = await user.transfer(asked.id);
  console.log("removed deposit:", found.status, found.reason);
  expect(found.status).not.toBe("completed");
});
