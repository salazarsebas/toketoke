/**
 * The ways money could be made twice or lost. Each case says what the user sees,
 * and ends with the books checked against Bitcoin.
 */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import { Operation, rpc, TransactionBuilder, xdr } from "@stellar/stellar-sdk";

import { chain, type Fixture, fixture } from "../e2e/lib/fixture.ts";
import * as user from "../e2e/lib/user.ts";

const SATS = 1_000_000n;
const net = (sats: bigint) => sats - sats / 1000n;

let f: Fixture;
beforeAll(async () => {
  f = await fixture({ separateGuardians: true });
}, 900_000);
afterAll(() => f?.stop());
afterEach(() => f.checkBooks());

/** The arguments of the contract call a transaction made. */
async function callOf(hash: string) {
  const found = await chain.server.getTransaction(hash);
  if (found.status !== rpc.Api.GetTransactionStatus.SUCCESS)
    throw new Error(`no ${hash}`);
  const tx = TransactionBuilder.fromXdr(
    found.envelopeXdr,
    chain.network.passphrase,
  );
  const operation = ("innerTransaction" in tx ? tx.innerTransaction : tx)
    .operations[0]!;
  const invoke = (operation as Operation.InvokeHostFunction).func;
  if (invoke.type !== "hostFunctionTypeInvokeContract")
    throw new Error("not a contract call");
  return invoke.invokeContract;
}

const replay = (contract: string, fn: string, args: xdr.ScVal[]) =>
  chain.send(
    `replay ${fn}`,
    Operation.invokeContractFunction({ contract, function: fn, args }),
    [f.holder.key],
  );

const refused = (sent: Promise<unknown>) =>
  sent.then(
    () => false,
    () => true,
  );

test("four operators instead of five mint nothing, the fifth completes it", async () => {
  const stopped = ["operator-5", "operator-6", "operator-7"];
  for (const name of stopped) await f.watch.stop(name);
  const d = await f.deposit(SATS);
  const before = await f.tokens();
  // Long enough for the four that run to have signed.
  for (let i = 0; i < 20; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  expect((await user.transfer(d.id)).status).not.toBe("completed");
  expect(await f.tokens()).toBe(before);

  f.watch.start("operator-5");
  await user.until(d.id, "completed", f.mine);
  expect(await f.tokens()).toBe(before + net(SATS));
  f.watch.start("operator-6");
  f.watch.start("operator-7");
});

test("a credit sent again, or changed, mints nothing", async () => {
  const d = await f.deposit(SATS);
  await user.until(d.id, "completed", f.mine);
  // The server may learn of the credit before it has read which transaction did it.
  let done: { destination_transaction: { hash: string } | null };
  for (let i = 0; ; i++) {
    done = (await user.transfer(d.id)) as unknown as typeof done;
    if (done.destination_transaction || i > 40) break;
    await Bun.sleep(3000);
  }
  expect(done.destination_transaction).not.toBeNull();
  const before = await f.tokens();
  const call = await callOf(done.destination_transaction!.hash);
  expect(call.functionName.toString()).toBe("credit");
  const contract = f.deployment.contracts.bridge;
  expect(await refused(replay(contract, "credit", call.args))).toBe(true);
  // The same proof for another output of the same transaction.
  const other = [...call.args];
  other[2] = xdr.ScVal.scvU32(
    call.args[2]!.type === "scvU32" ? call.args[2].u32 ^ 1 : 0,
  );
  expect(await refused(replay(contract, "credit", other))).toBe(true);
  expect(await f.tokens()).toBe(before);
});

test("a recipient without a trustline is told, and gets it once after adding one", async () => {
  const late = await user.account(chain, f.deployment, false);
  const d = await f.deposit(SATS, late.address);
  const waiting = await user.until(d.id, "action_required", f.mine);
  expect(waiting.reason).toBe("trustline_missing");
  await late.trust();
  await user.until(d.id, "completed", f.mine);
  expect(await f.tokens(late.address)).toBe(net(SATS));
});

test("a deposit below the minimum is not credited", async () => {
  const before = await f.tokens();
  const d = await f.deposit(SATS).then(async (first) => {
    await user.until(first.id, "completed", f.mine);
    await f.bitcoin.wallet("sendtoaddress", [first.address, 0.00002]);
    return first;
  });
  for (let i = 0; i < 8; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  // Only the first, proper deposit to that address arrived as tokens.
  expect(await f.tokens()).toBe(before + net(SATS));
  expect((await user.transfer(d.id)).status).toBe("completed");
});

test("the server killed at every step pays each side once", async () => {
  const before = await f.tokens();
  const restart = async () => {
    await f.api.kill();
    await f.api.start();
  };
  /** Kills and restarts each time the transfer is seen somewhere new. */
  const battered = async (id: string) => {
    let seen = "";
    await user.until(
      id,
      "completed",
      async () => {
        const now = await user.transfer(id);
        const step = `${now.status} ${now.step}`;
        if (step !== seen) {
          seen = step;
          await restart();
        }
        await f.mine();
      },
      600,
    );
  };

  const d = await f.deposit(SATS);
  await battered(d.id);
  expect(await f.tokens()).toBe(before + net(SATS));

  const w = await f.withdraw(400_000n);
  await battered(w.id);
  for (let i = 0; i < 4; i++) await f.mine();
  expect(await f.received(w.recipient)).toBe(399_500n);
  expect(await f.tokens()).toBe(before + net(SATS) - 400_000n);
});

test("the database gone in the middle changes nothing", async () => {
  const before = await f.tokens();
  const d = await f.deposit(SATS);
  await f.mine();
  await f.database.stop();
  for (let i = 0; i < 6; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  await f.database.start();
  await user.until(d.id, "completed", f.mine);
  expect(await f.tokens()).toBe(before + net(SATS));
});

test("a deposit that leaves the chain mints nothing", async () => {
  const before = await f.tokens();
  const refund = await f.bitcoin.wallet<string>("getnewaddress", [
    "",
    "bech32",
  ]);
  const transfer = await user.deposit(f.holder.address, SATS, refund);
  const next = transfer.next_action as { deposit_address: { address: string } };
  const address = next.deposit_address.address;

  // One coin, spent twice: first to the deposit address, then back to ourselves.
  const [coin] = await f.bitcoin.wallet<
    { txid: string; vout: number; amount: number }[]
  >("listunspent", [101]);
  const spend = async (to: string, btc: number) => {
    const raw = await f.bitcoin.wallet("createrawtransaction", [
      [{ txid: coin!.txid, vout: coin!.vout, sequence: 0xfffffffd }],
      [{ [to]: Number(btc.toFixed(8)) }],
    ]);
    const signed = await f.bitcoin.wallet<{ hex: string }>(
      "signrawtransactionwithwallet",
      [raw],
    );
    return signed.hex;
  };
  const paid = await spend(address, coin!.amount - 0.0001);
  await f.bitcoin.wallet("sendrawtransaction", [paid, 0]);
  await f.mine();
  const block = await f.bitcoin.node.call<string>("getbestblockhash");
  await f.bitcoin.node.call("invalidateblock", [block]);
  const back = await f.bitcoin.wallet<string>("getnewaddress");
  const double = await spend(back, coin!.amount - 0.001);
  await f.bitcoin.wallet("sendrawtransaction", [double, 0]);
  for (let i = 0; i < 10; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  expect(await f.tokens()).toBe(before);
  expect((await user.transfer(transfer.id)).status).not.toBe("completed");
});

test("cancel right after the request: tokens back or payout, never both", async () => {
  const before = await f.tokens();
  const w = await f.withdraw(400_000n);
  const { args } = await callOf(w.hash);
  const owner = args[0]!;
  const salt = args[1]!;
  const contract = f.deployment.contracts.bridge;
  const id = await chain.read(contract, "withdrawal_id", owner, salt);
  const cancelled = await chain
    .send(
      "cancel",
      Operation.invokeContractFunction({
        contract,
        function: "cancel",
        args: [id, owner],
      }),
      [f.holder.key],
    )
    .then(
      () => true,
      () => false,
    );
  for (let i = 0; i < 15; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  if (cancelled) {
    expect(await f.tokens()).toBe(before);
    expect(await f.received(w.recipient)).toBe(0n);
  } else {
    await user.until(w.id, "completed", f.mine);
    expect(await f.tokens()).toBe(before - 400_000n);
    expect(await f.received(w.recipient)).toBe(399_500n);
  }
});
