/**
 * For Ethereum, Solana and Starknet, with a node of each network, the server and the
 * guardians, on Stellar: a deposit until tokens arrive, a withdrawal until the coins
 * arrive, and a deposit that its depositor takes back. Beside that, each network does one
 * thing more: new guardians, a memo and a sign of life, a recovery. The networks run side
 * by side, each with accounts of its own.
 */
import { afterAll, beforeAll, describe, expect, test } from "bun:test";

import { Address, Asset, Operation, scValToNative } from "@stellar/stellar-sdk";

import {
  balance,
  countReserve,
  countVault,
} from "../../examples/count-reserve.ts";
import { send } from "../../examples/take-back-vault.ts";
import {
  ApiError,
  chains,
  Toketoke,
  type TransferRequest,
} from "../../packages/sdk/src/index.ts";
import { esplora } from "./lib/esplora.ts";
import { chain, type Fixture, fixture } from "./lib/fixture.ts";
import {
  type Kind,
  type Networks,
  networks,
  randomKey,
  type Route,
  vaultTool,
} from "./lib/routes.ts";
import { SERVER } from "./lib/stack.ts";
import * as user from "./lib/user.ts";
import {
  groupsOf,
  inTime,
  keys,
  newIdentity,
  oldName,
  received,
} from "./lib/vaults.ts";

/** Seconds a transfer may take. */
const PATIENCE = 600;

let others: Networks;
let f: Fixture;
let toketoke: Toketoke;
beforeAll(async () => {
  others = await networks();
  f = await fixture({ others });
  toketoke = new Toketoke({
    baseUrl: SERVER,
    rpc: f.deployment.stellar.rpc,
    passphrase: f.deployment.stellar.passphrase,
    routes: f.deployment.routes!,
  });
}, 900_000);
afterAll(async () => {
  await (f ? f.stop() : others?.stop());
});

/** Right after a start the server has not read the routes yet, and says they are paused. */
async function create(request: TransferRequest) {
  for (let tries = 0; ; tries++) {
    try {
      return await toketoke.createTransfer(request);
    } catch (error) {
      const paused = error instanceof ApiError && error.code === "route_paused";
      if (!paused || tries === 40) throw error;
      await Bun.sleep(3000);
    }
  }
}

/** A Stellar account that accepts the token of a route, unless it should not yet. */
async function holder(route: Route, trusts = true) {
  const account = await user.account(chain, f.deployment, false);
  if (trusts) {
    const [code, issuer] = route.token_asset.split(":");
    const trust = Operation.changeTrust({ asset: new Asset(code!, issuer) });
    await chain.send("trustline", trust, [account.key]);
  }
  return account;
}
type Holder = Awaited<ReturnType<typeof holder>>;

async function tokens(route: Route, account: Holder): Promise<bigint> {
  const who = new Address(account.address).toScVal();
  const found = await chain.read(route.contracts.token, "balance", who);
  return scValToNative(found) as bigint;
}

/** Smallest units of the coin in one unit of the token. */
const factor = (route: Route) => 10n ** BigInt(route.decimals - 7);

const url = (route: Route) => others.nodes[route.kind].url;

/** What the vault holds is what exists on Stellar, to the unit. */
async function checkBooks(route: Route) {
  const { locked, tokens: issued } = await countVault(route, {
    rpc: f.deployment.stellar.rpc,
    node: url(route),
    passphrase: f.deployment.stellar.passphrase,
  });
  expect(locked).toBe(issued);
}

/** Asks for a deposit address, with an address on the other network as the way back. */
async function depositAddress(
  route: Route,
  recipient: string,
  refundAddress: string,
  memo?: string,
) {
  const request = {
    asset: route.asset,
    source_chain: route.chain,
    destination_chain: chains.stellarTestnet,
    amount: {
      units: 20n * BigInt(route.rules.minimum) * factor(route),
      decimals: route.decimals,
    },
    recipient,
    refund_address: refundAddress,
    ...(memo && { memo }),
  };
  const { id, instructions } = await create(request);
  if (instructions?.type !== "send_to_vault")
    throw new Error("no address to send to");
  const { receive } = await toketoke.quote(request);
  return {
    id,
    ...instructions,
    sent: request.amount.units / factor(route),
    receive: receive.units,
  };
}

/** A deposit until tokens arrive. Any way of getting coins to the address is one. */
async function deposit(route: Route, to: Holder, memo?: string) {
  const tool = await vaultTool(route.kind);
  const back = tool.account(randomKey());
  const d = await depositAddress(route, to.address, back, memo);
  await tool.fund(url(route), d.address, d.sent);
  const done = await user.until(d.id, "completed", undefined, PATIENCE);
  expect(await tokens(route, to)).toBe(d.receive);
  return { ...d, done };
}

/** A withdrawal until the coins arrive. */
async function withdraw(route: Route, from: Holder, units: bigint) {
  const before = await tokens(route, from);
  const recipient = (await vaultTool(route.kind)).account(randomKey());
  const request = {
    asset: route.asset,
    source_chain: chains.stellarTestnet,
    destination_chain: route.chain,
    amount: { units, decimals: 7 },
    sender: from.address,
    recipient,
  };
  const { id, instructions } = await create(request);
  if (instructions?.type !== "invoke_stellar_contract")
    throw new Error("nothing to sign");
  const { receive } = await toketoke.quote(request);
  await user.sign(chain, from.key, instructions);
  await user.until(id, "completed", undefined, PATIENCE);
  expect(await balance(route, url(route), recipient)).toBe(receive.units);
  expect(await tokens(route, from)).toBe(before - units);
}

/** An account of the depositor on the network, which can pay for a call. */
async function depositor(route: Route) {
  if (route.kind === "starknet") {
    // An account there is a contract. The node has some ready.
    const response = await fetch(url(route), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: '{"jsonrpc":"2.0","id":1,"method":"devnet_getPredeployedAccounts"}',
    });
    const { result } = (await response.json()) as {
      result: { address: string; private_key: string }[];
    };
    const { address, private_key } = result[0]!;
    const key = private_key.slice(2).padStart(64, "0");
    return { address, key: Buffer.from(key, "hex") };
  }
  const tool = await vaultTool(route.kind);
  const key = randomKey();
  const address = tool.account(key);
  await tool.fund(url(route), address, 100n * BigInt(route.rules.minimum));
  return { address, key: Buffer.from(key, "hex") };
}

/**
 * The server calls a deposit refunded only when no sweep by somebody else can still come
 * out, which takes up to an hour. This lets the hour pass in its database.
 */
async function anHourLater(route: Route) {
  const db = new Bun.SQL(f.database.url);
  await db`UPDATE route_addresses SET gone_at = gone_at - interval '2 hours' WHERE asset = ${route.asset}`;
  await db.close();
}

/** The recipient does not accept the token yet, and the depositor does not wait for it. */
async function takeBack(route: Route) {
  const to = await holder(route, false);
  const from = await depositor(route);
  const d = await depositAddress(route, to.address, from.address);
  await (await vaultTool(route.kind)).fund(url(route), d.address, d.sent);
  const held = await user.until(d.id, "action_required", undefined, PATIENCE);
  expect(held.reason).toBe("trustline_missing");
  const coins = d.sent * factor(route);
  expect(await balance(route, url(route), d.address)).toBe(coins);
  const before = await balance(route, url(route), from.address);
  await send(d.refund.call, from.address, from.key, url(route));
  expect(await balance(route, url(route), d.address)).toBe(0n);
  // All of it, less what the call itself costs.
  const gained = (await balance(route, url(route), from.address)) - before;
  expect(gained).toBeGreaterThan((coins * 99n) / 100n);
  await user.until(d.id, "refunded", () => anHourLater(route), PATIENCE);
}

async function status(route: Route) {
  const { vaults } = await toketoke.getStatus();
  return vaults!.find((vault) => vault.asset === route.asset)!;
}

async function untilStatus(route: Route, set: number, pending: string | null) {
  for (let tries = 0; ; tries++) {
    const now = await status(route);
    if (now.set === set && (now.pending?.kind ?? null) === pending) return;
    if (tries === 60) throw new Error(JSON.stringify(now));
    await Bun.sleep(3000);
  }
}

/**
 * Three operators and two co-signers get new keys, so that no quorum of the old ones is
 * left among both, and what the vault pays afterwards needs the new ones.
 */
async function newGuardians(route: Route, who: Holder) {
  const now = groupsOf(route.asset);
  const changed = ["operator-5", "operator-6", "operator-7"].concat(
    "cosigner-2",
    "cosigner-3",
  );
  const added = changed.map((name) => `next-${name}`);
  const names = new Map(
    changed.map((name) => [oldName(name), newIdentity(`next-${name}`, name)]),
  );
  const replace = (group: (typeof now)["operators"]) => ({
    quorum: group.quorum,
    names: group.names.map((name) => names.get(name) ?? name).sort(),
  });
  const next = {
    ...now,
    operators: replace(now.operators),
    cosigners: replace(now.cosigners),
  };
  const { gateway } = route.contracts;
  const propose = await keys("propose", gateway, route.asset, next).sign([
    ...[1, 2, 3, 4, 5].map((n) => `operator-${n}`),
    "cosigner-1",
    "cosigner-2",
  ]);
  expect(await propose()).toMatchObject({ ok: true });
  await untilStatus(route, 1, "guardians");
  const accept = await keys("accept", gateway, route.asset, next).sign([
    "operator-1",
    "operator-2",
    ...added.slice(0, 3),
    "cosigner-1",
    "next-cosigner-2",
  ]);
  expect(await accept()).toMatchObject({ ok: true });
  await untilStatus(route, 2, null);
  // Beside the guardians that run: the other vaults still have the old keys.
  f.watch.start("next", added);
  await withdraw(route, who, (await tokens(route, who)) / 2n);
}

/** Nothing is deposited, and the vault still learns that its guardians are there. */
async function signOfLife(route: Route) {
  const groups = groupsOf(route.asset);
  const vault = keys("propose", route.contracts.gateway, route.asset, groups);
  const before = await vault.lastSign();
  const deadline = Date.now() + 300_000;
  while ((await vault.lastSign()) === before) {
    if (Date.now() > deadline) throw new Error(`no sign since ${before}`);
    await Bun.sleep(5000);
  }
}

/** The clock of Starknet's node only moves when it makes a block. */
const block = (route: Route) =>
  fetch(url(route), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: '{"jsonrpc":"2.0","id":1,"method":"devnet_createBlock"}',
  });

/** The guardians are gone as far as this vault knows, and its recovery holders act. */
async function recovery(route: Route) {
  const fresh = (name: string) => newIdentity(`${route.asset}-fresh-${name}`);
  const next = {
    operators: {
      quorum: 2,
      names: ["operator-1", "operator-2", "operator-3"].map(fresh).sort(),
    },
    cosigners: { quorum: 1, names: [fresh("cosigner-1")] },
    recovery: groupsOf(route.asset).recovery,
  };
  const { gateway } = route.contracts;
  const holders = [1, 2].map((n) => `${route.asset}-vault-recovery-${n}`);
  const recover = await keys("recover", gateway, route.asset, next).sign(
    holders,
  );
  // Refused until the vault has been quiet for long enough.
  await inTime(recover, () => block(route));
  await untilStatus(route, 1, "recovery");
  const accept = await keys("accept", gateway, route.asset, next).sign(
    ["operator-1", "operator-2", "cosigner-1"].map(
      (name) => `${route.asset}-fresh-${name}`,
    ),
  );
  expect((await accept()).ok).toBe(false);
  await inTime(accept, () => block(route));
  await untilStatus(route, 2, null);
}

describe("vaults", () => {
  const route = (kind: Kind) =>
    f.deployment.routes!.find((r) => r.kind === kind)!;

  /** A deposit and half of it back, and a deposit that is taken back meanwhile. */
  async function bothWays(on: Route, also: Promise<unknown>[] = []) {
    const who = await holder(on);
    const [done] = await Promise.all([deposit(on, who), takeBack(on), ...also]);
    await checkBooks(on);
    await withdraw(on, who, done.sent / 2n);
    await checkBooks(on);
    return who;
  }

  test.concurrent(
    "ethereum: both ways, a deposit taken back, new guardians",
    async () => {
      const on = route("ethereum");
      await newGuardians(on, await bothWays(on));
      await checkBooks(on);
    },
    900_000,
  );

  test.concurrent(
    "solana: both ways, a deposit taken back, a memo, a sign of life",
    async () => {
      const on = route("solana");
      const shared = await holder(on);
      const memo = async () => {
        const d = await deposit(on, shared, "18446744073709551615");
        const { hash } = d.done.destination_transaction!;
        expect(await received(chain, on.contracts.token, hash)).toEqual({
          to: shared.address,
          amount: d.receive,
          to_muxed_id: 18446744073709551615n,
        });
      };
      await bothWays(on, [memo()]);
      await signOfLife(on);
    },
    900_000,
  );

  test.concurrent(
    "starknet: both ways, a deposit taken back, recovery",
    async () => {
      const on = route("starknet");
      await bothWays(on);
      await recovery(on);
    },
    900_000,
  );
});

/** A part of the work that fails again and again can go unnoticed, because the others go on. */
test("no job of the server is stuck", async () => {
  const db = new Bun.SQL(f.database.url);
  const failing = async () =>
    (await db`SELECT kind, last_error FROM jobs WHERE last_error IS NOT NULL ORDER BY kind`) as {
      kind: string;
      last_error: string;
    }[];
  let left = await failing();
  for (let tries = 0; left.length && tries < 20; tries++) {
    await Bun.sleep(3000);
    left = await failing();
  }
  expect(left.map((job) => `${job.kind}: ${job.last_error}`)).toEqual([]);
  await db.close();
}, 90_000);

test("the bitcoin reserve is counted with other vaults next to it", async () => {
  const explorer = esplora(f.bitcoin.node);
  try {
    const { rpc, passphrase } = f.deployment.stellar;
    const horizon = process.env.STELLAR_HORIZON_URL;
    const count = await countReserve({
      bridge: f.deployment.contracts.bridge,
      api: SERVER,
      rpc,
      horizon: horizon ?? "https://horizon-testnet.stellar.org",
      bitcoin: explorer.url,
      passphrase,
    });
    expect(count).toMatchObject({ covered: true, locked: 0n, tokens: 0n });
  } finally {
    await explorer.stop();
  }
}, 120_000);
