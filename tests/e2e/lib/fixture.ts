/** Everything a test needs, running: node, database, deployment, server, guardians, one holder. */
import { expect } from "bun:test";
import { existsSync } from "node:fs";
import { join } from "node:path";

import { Address, Networks, scValToNative } from "@stellar/stellar-sdk";

import { Chain } from "../../../tools/deploy/src/stellar.ts";
import { coins, problems, readBooks } from "./books.ts";
import { DATA, regtest } from "./regtest.ts";
import type { Networks as Others } from "./routes.ts";
import { deployLab, guardians, postgres, server } from "./stack.ts";
import * as user from "./user.ts";

const REGTEST_GENESIS =
  "0f9188f13cb7b2c71f2a335e3a4fc328bf5beb436012afca590b1a11466e2206";

export const chain = new Chain({
  rpcUrl: process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org",
  passphrase: process.env.STELLAR_PASSPHRASE ?? Networks.TESTNET,
  friendbotUrl:
    process.env.STELLAR_FRIENDBOT_URL ?? "https://friendbot.stellar.org",
});

/** The wallet that pays the miner of a payout has to hold something. */
async function fundFeeWallet(
  bitcoin: Awaited<ReturnType<typeof regtest>>,
  publicKey: string,
) {
  const { descriptor } = await bitcoin.node.call<{
    descriptor: string;
  }>("getdescriptorinfo", [`wpkh(${publicKey})`]);
  const [address] = await bitcoin.node.call<string[]>("deriveaddresses", [
    descriptor,
  ]);
  await bitcoin.wallet("sendtoaddress", [address, 0.01]);
  await bitcoin.mine(1);
}

const BLOCK_MS = 10_000;
/**
 * Longest that the bridge may take to learn that a payout is final. What a killed
 * server was doing at that moment is taken up again after two minutes.
 */
const SETTLE_MS = 180_000;

export interface Sources {
  /** The server's Stellar RPC. */
  serverRpc?: string;
  /** The second Stellar RPC of every guardian. */
  secondRpc?: string;
  /** More settings for the server. */
  env?: Record<string, string>;
  /** One guardian process per identity. */
  separateGuardians?: boolean;
  /** Nodes of the networks with vaults. The fixture stops them. */
  others?: Others;
}

export async function fixture(sources: Sources = {}) {
  const bitcoin = await regtest();
  const database = await postgres();
  const { others } = sources;
  // Their nodes start empty, so there is nothing to keep.
  const keep =
    !others &&
    process.env.E2E_KEEP === "1" &&
    existsSync(join(DATA, "lab.json"));
  const deployment = await deployLab(bitcoin.url, !keep, others?.env);
  await fundFeeWallet(bitcoin, deployment.fee_wallet_public_key);
  const api = server(deployment, {
    bitcoinUrl: bitcoin.watchUrl,
    databaseUrl: database.url,
    env: { ...others?.env, ...sources.env },
  });
  await api.start();
  const watch = guardians(deployment, {
    separate: sources.separateGuardians,
    bitcoinUrl: bitcoin.watchUrl,
    // Another spelling of the same service: public ones refuse ten guardians at once.
    secondRpc: sources.secondRpc ?? `${deployment.stellar.rpc}/`,
    genesis: REGTEST_GENESIS,
    nodes: others?.nodes,
  });
  watch.startAll();
  const holder = await user.account(chain, deployment);
  const depositAddresses: string[] = [];
  let mined = 0;

  const tokens = async (account = holder.address) => {
    const address = new Address(account).toScVal();
    const balance = await chain.read(
      deployment.asset.contract,
      "balance",
      address,
    );
    return (scValToNative(balance) as bigint) * 10n;
  };

  /**
   * Blocks keep coming while we wait, as on a real chain, but no faster than the
   * server relays headers to the light client.
   */
  const mine = async () => {
    if (Date.now() - mined < BLOCK_MS) return;
    mined = Date.now();
    await bitcoin.mine(1);
  };

  return {
    bitcoin,
    database,
    deployment,
    api,
    watch,
    holder,
    /** Sats of tokens an account holds. */
    tokens,
    mine,

    /** Sats of tokens that exist. */
    supply: async () => (await readBooks(chain, deployment)).supplySats,

    /** Asks for a deposit address and, unless told not to, pays it. */
    async deposit(sats: bigint, recipient = holder.address) {
      const refund = await bitcoin.wallet<string>("getnewaddress", [
        "",
        "bech32",
      ]);
      const transfer = await user.deposit(recipient, sats, refund);
      const next = transfer.next_action as {
        deposit_address: { address: string };
      };
      const address = next.deposit_address.address;
      depositAddresses.push(address);
      const txid = await bitcoin.wallet<string>("sendtoaddress", [
        address,
        Number(sats) / 1e8,
      ]);
      return { id: transfer.id, address, txid };
    },

    /** Requests a withdrawal and signs it, as the holder. */
    async withdraw(sats: bigint) {
      const recipient = await bitcoin.wallet<string>("getnewaddress", [
        "",
        "bech32",
      ]);
      // Right after a start the server has not read its fee wallet yet, and
      // says that withdrawals are unavailable.
      const ask = () => user.withdrawal(holder.address, sats, recipient);
      let transfer: Awaited<ReturnType<typeof ask>> | undefined;
      for (let i = 0; !transfer; i++) {
        transfer = await ask().catch(async (error) => {
          if (i === 40 || !String(error).includes("route_paused")) throw error;
          await Bun.sleep(3000);
          return undefined;
        });
      }
      const hash = await user.sign(chain, holder.key, transfer.next_action);
      return { id: transfer.id, recipient, hash };
    },

    /** Sats an address has received in confirmed blocks. */
    async received(address: string) {
      const btc = await bitcoin.wallet<number>("getreceivedbyaddress", [
        address,
        1,
      ]);
      return BigInt(Math.round(btc * 1e8));
    },

    /**
     * Stellar's books against Bitcoin. Holds whenever nothing is in flight: a
     * payout is done when Bitcoin says so, and the bridge learns it one
     * transaction later.
     */
    async checkBooks() {
      const found = async () => {
        const { books, supplySats } = await readBooks(chain, deployment);
        const held = await coins(
          chain,
          bitcoin.node,
          deployment,
          depositAddresses,
        );
        return problems(books, supplySats, held);
      };
      const deadline = Date.now() + SETTLE_MS;
      let wrong = await found();
      while (wrong.length > 0 && Date.now() < deadline) {
        await Bun.sleep(3000);
        wrong = await found();
      }
      expect(wrong).toEqual([]);
    },

    async stop() {
      await watch.stopAll();
      await api.kill();
      await database.stop();
      await bitcoin.stop();
      await others?.stop();
    },
  };
}
export type Fixture = Awaited<ReturnType<typeof fixture>>;
