/** A stop by one watcher: what the website says, what still works, and who signed last. */
import { afterAll, afterEach, beforeAll, expect, test } from "bun:test";

import {
  Address,
  nativeToScVal,
  Operation,
  type xdr,
} from "@stellar/stellar-sdk";

import { Keys } from "../../tools/deploy/src/keys.ts";
import { chain, type Fixture, fixture } from "../e2e/lib/fixture.ts";
import { SERVER } from "../e2e/lib/stack.ts";
import * as user from "../e2e/lib/user.ts";

interface Status {
  directions: {
    direction: string;
    status: string;
    stopped_by: unknown;
    since: string | null;
    until: string | null;
  }[];
  guardians: {
    members: { role: string; last_signed_at: string | null }[];
  };
}

const status = async () =>
  (await (await fetch(`${SERVER}/v1/status`)).json()) as Status;

let f: Fixture;
beforeAll(async () => {
  f = await fixture();
}, 900_000);
afterAll(() => f?.stop());
afterEach(() => f.checkBooks());

/** Waits for the server to have read the chain again. */
async function seen(done: (s: Status) => boolean): Promise<Status> {
  for (let i = 0; ; i++) {
    const found = await status();
    if (done(found) || i > 40) return found;
    await f.mine();
    await Bun.sleep(3000);
  }
}

const bridge = (fn: string, args: xdr.ScVal[]) =>
  Operation.invokeContractFunction({
    contract: f.deployment.contracts.bridge,
    function: fn,
    args,
  });

/** Five of the seven operators, as the council asks. */
async function council(fn: string) {
  const keys = new Keys("lab");
  const five = [1, 2, 3, 4, 5].map((i) =>
    keys.stellar(`operator-${i}.stellar`),
  );
  const account = keys.stellar("council").publicKey();
  await chain.send(fn, bridge(fn, []), five, undefined, account);
}

test("operators and co-signers are named as signers after a credit and a payout", async () => {
  const d = await f.deposit(1_000_000n);
  await user.until(d.id, "completed", f.mine);
  const after = await seen((s) =>
    s.guardians.members.some((m) => m.last_signed_at),
  );
  const operators = after.guardians.members.filter(
    (m) => m.role === "operator" && m.last_signed_at,
  );
  expect(operators.length).toBeGreaterThanOrEqual(5);

  const w = await f.withdraw(400_000n);
  await user.until(w.id, "completed", f.mine, 600);
  const later = await seen((s) =>
    s.guardians.members.some((m) => m.role === "cosigner" && m.last_signed_at),
  );
  const cosigners = later.guardians.members.filter(
    (m) => m.role === "cosigner" && m.last_signed_at,
  );
  expect(cosigners.length).toBeGreaterThanOrEqual(2);
});

test("stopped credits hold a deposit, say who stopped them, and the council resumes", async () => {
  const watcher = new Keys("lab").stellar("cosigner-1.stellar");
  const before = await f.tokens();
  const by = new Address(watcher.publicKey()).toScVal();
  await chain.send("stop_credits", bridge("stop_credits", [by]), [watcher]);

  const d = await f.deposit(1_000_000n);
  const stopped = await seen((s) => Boolean(s.directions[0]!.stopped_by));
  console.log("stopped", JSON.stringify(stopped.directions[0]));
  expect(stopped.directions[0]!.status).not.toBe("open");
  expect(stopped.directions[0]!.stopped_by).toBe(watcher.publicKey());
  expect(stopped.directions[0]!.since).not.toBeNull();
  const held = await user.until(d.id, "on_hold", f.mine);
  expect(held.reason).toBe("stopped");
  expect(await f.tokens()).toBe(before);

  await council("resume_credits");
  await user.until(d.id, "completed", f.mine, 600);
  expect(await f.tokens()).toBe(before + 999_000n);
});

test("stopped payouts approve nothing, the owner can cancel, the council resumes", async () => {
  const watcher = new Keys("lab").stellar("operator-2.stellar");
  const before = await f.tokens();
  // Prepared while open and signed during the stop: the contract takes it and
  // nobody approves it.
  const recipient = await f.bitcoin.wallet<string>("getnewaddress", [
    "",
    "bech32",
  ]);
  const asked = await user.withdrawal(f.holder.address, 400_000n, recipient);
  const by = new Address(watcher.publicKey()).toScVal();
  await chain.send("stop_payouts", bridge("stop_payouts", [by]), [watcher]);
  const stopped = await seen((s) => Boolean(s.directions[1]!.stopped_by));
  console.log("stopped", JSON.stringify(stopped.directions[1]));
  expect(stopped.directions[1]!.stopped_by).toBe(watcher.publicKey());
  expect(stopped.directions[1]!.since).not.toBeNull();
  expect(stopped.directions[1]!.until).not.toBeNull();

  // The API takes no new one now.
  const refused = await user
    .withdrawal(f.holder.address, 400_000n, recipient)
    .then(() => "accepted", String);
  expect(refused).toContain("route_paused");
  await user.sign(chain, f.holder.key, asked.next_action);
  for (let i = 0; i < 10; i++) {
    await f.mine();
    await Bun.sleep(3000);
  }
  expect(await f.received(recipient)).toBe(0n);
  const found = await user.transfer(asked.id);
  console.log("withdrawal while stopped:", found.status, found.reason);
  const owner = new Address(f.holder.address).toScVal();
  const salt = new Bun.CryptoHasher("sha256").update(asked.id).digest();
  const id = await chain.read(
    f.deployment.contracts.bridge,
    "withdrawal_id",
    owner,
    nativeToScVal(salt),
  );
  await chain.send("cancel", bridge("cancel", [id, owner]), [f.holder.key]);
  expect(await f.tokens()).toBe(before);

  await council("resume_payouts");
  const w = await f.withdraw(400_000n);
  await user.until(w.id, "completed", f.mine, 600);
  expect(await f.received(w.recipient)).toBe(399_500n);
});
