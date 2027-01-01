/** A regtest node of our own, apart from anything else on the machine. */
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { bitcoind } from "../../../tools/deploy/src/bitcoin.ts";

export const DATA = process.env.E2E_DATA ?? join(tmpdir(), "toketoke-e2e");
const RPC_PORT = Number(process.env.E2E_BITCOIN_PORT ?? 28443);
const MINER = "miner";
/** Watch-only: the server imports the addresses it follows into it. */
const WATCH = "watch";
/** A coinbase can be spent after 100 blocks. */
const MATURITY = 101;

export async function regtest() {
  const dir = join(DATA, "bitcoin");
  const conf = join(dir, "bitcoin.conf");
  mkdirSync(dir, { recursive: true });
  if (!existsSync(conf)) {
    const lines = [
      "regtest=1",
      "server=1",
      "txindex=1",
      "fallbackfee=0.0001",
      // Ten guardians and a server ask at once, and an import holds its thread.
      "rpcthreads=8",
      "rpcworkqueue=256",
      // From version 32 on, a node leaves more than 16 connections without an answer. Earlier ones ignore this.
      "rpcmaxconnections=128",
      "[regtest]",
      "rpcuser=e2e",
      `rpcpassword=${randomBytes(16).toString("hex")}`,
      `rpcport=${RPC_PORT}`,
      "rpcbind=127.0.0.1",
      "rpcallowip=127.0.0.1",
      "listen=0",
    ];
    writeFileSync(conf, `${lines.join("\n")}\n`, { mode: 0o600 });
  }
  const password = /rpcpassword=(\w+)/.exec(readFileSync(conf, "utf8"))![1];
  const url = `http://e2e:${password}@127.0.0.1:${RPC_PORT}`;
  const node = bitcoind(url);

  const answers = () =>
    node.tipHeight().then(
      () => true,
      () => false,
    );
  let child: ReturnType<typeof Bun.spawn> | undefined;
  if (!(await answers())) {
    child = Bun.spawn(["bitcoind", `-datadir=${dir}`], {
      stdout: "ignore",
      stderr: "inherit",
    });
    for (let i = 0; !(await answers()); i++) {
      if (i > 100) throw new Error("bitcoind did not start");
      await Bun.sleep(200);
    }
  }
  const wallets = await node.call<string[]>("listwallets");
  for (const [name, watchOnly] of [
    [MINER, false],
    [WATCH, true],
  ] as const) {
    if (wallets.includes(name)) continue;
    await node
      .call("createwallet", [name, watchOnly, watchOnly])
      .catch(() => node.call("loadwallet", [name]));
  }
  const wallet = <T = unknown>(method: string, params: unknown[] = []) =>
    node.call<T>(method, params, MINER);
  const mine = async (blocks: number) =>
    node.call("generatetoaddress", [blocks, await wallet("getnewaddress")]);
  const height = await node.tipHeight();
  if (height < MATURITY) await mine(MATURITY - height);

  return {
    url,
    /** For the server and the guardians, which look up addresses. */
    watchUrl: `${url}/wallet/${WATCH}`,
    node,
    wallet,
    mine,
    /** A node that was already running is left running. */
    async stop() {
      if (!child) return;
      await node.call("stop");
      await child.exited;
    },
  };
}
