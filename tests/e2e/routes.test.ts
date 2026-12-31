/**
 * For Ethereum, Solana and Starknet: a deposit until tokens arrive and a withdrawal until
 * the coins arrive, with a node of each network, the server and the guardians, on Stellar.
 */
import { afterAll, beforeAll, describe, expect, test } from "bun:test";

import { Address, Asset, Operation, scValToNative } from "@stellar/stellar-sdk";

import {
  balance,
  countReserve,
  countVault,
} from "../../examples/count-reserve.ts";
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

const fee = (route: Route, units: bigint) => {
  const least = BigInt(route.rules.fee_min);
  const rate = (units * BigInt(route.rules.fee_ppm)) / 1_000_000n;
  return rate > least ? rate : least;
};

/** Smallest units of the coin in one unit of the token. */
const factor = (route: Route) => 10n ** BigInt(route.decimals - 7);

async function tokens(route: Route): Promise<bigint> {
  const holder = new Address(f.holder.address).toScVal();
  const found = await chain.read(route.contracts.token, "balance", holder);
  return scValToNative(found) as bigint;
}

/** What the vault holds is what exists on Stellar, to the unit. */
async function checkBooks(route: Route) {
  const { locked, tokens: issued } = await countVault(route, {
    rpc: f.deployment.stellar.rpc,
    node: others.nodes[route.kind].url,
    passphrase: f.deployment.stellar.passphrase,
  });
  expect(locked).toBe(issued);
}

for (const kind of ["ethereum", "solana", "starknet"] as Kind[]) {
  describe(kind, () => {
    let route: Route;
    /** What is deposited, in units of the token. */
    let sent: bigint;
    beforeAll(async () => {
      route = f.deployment.routes!.find((r) => r.kind === kind)!;
      sent = 100n * BigInt(route.rules.minimum);
      const [code, issuer] = route.token_asset.split(":");
      const asset = new Asset(code!, issuer);
      const trust = Operation.changeTrust({ asset });
      await chain.send("trustline", trust, [f.holder.key]);
    }, 60_000);

    test("a deposit until tokens arrive", async () => {
      const { id, instructions } = await create({
        asset: route.asset,
        source_chain: route.chain,
        destination_chain: chains.stellarTestnet,
        amount: { units: sent * factor(route), decimals: route.decimals },
        recipient: f.holder.address,
      });
      if (instructions?.type !== "send_to_vault")
        throw new Error("no address to send to");
      // Any way of getting coins to the address is a deposit.
      const { url } = others.nodes[kind];
      await (await vaultTool(kind)).fund(url, instructions.address, sent);
      await user.until(id, "completed", undefined, PATIENCE);
      expect(await tokens(route)).toBe(sent - fee(route, sent));
      await checkBooks(route);
    }, 700_000);

    test("a withdrawal until the coins arrive", async () => {
      const units = sent / 2n;
      const before = await tokens(route);
      const recipient = (await vaultTool(kind)).account(randomKey());
      const { id, instructions } = await create({
        asset: route.asset,
        source_chain: chains.stellarTestnet,
        destination_chain: route.chain,
        amount: { units, decimals: 7 },
        sender: f.holder.address,
        recipient,
      });
      if (instructions?.type !== "invoke_stellar_contract")
        throw new Error("nothing to sign");
      await user.sign(chain, f.holder.key, instructions);
      await user.until(id, "completed", undefined, PATIENCE);
      const { url } = others.nodes[kind];
      expect(await balance(route, url, recipient)).toBe(
        (units - fee(route, units)) * factor(route),
      );
      expect(await tokens(route)).toBe(before - units);
      await checkBooks(route);
    }, 700_000);
  });
}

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
