/** A node of each network that has a vault, of our own and on ports that were free. */
import { mkdirSync, readFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";

import { DATA } from "./regtest.ts";
import { REPOSITORY } from "./stack.ts";

export interface Node {
  url: string;
  stop(): Promise<void>;
}

function free(port = 0): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer()
      .on("error", fail)
      .listen(port, "127.0.0.1", () => {
        const found = (server.address() as { port: number }).port;
        server.close(() => done(found));
      });
  });
}

/** Solana serves subscriptions on the port after the one for requests. */
async function freePair(): Promise<number> {
  for (;;) {
    const port = await free();
    if (
      await free(port + 1).then(
        () => true,
        () => false,
      )
    )
      return port;
  }
}

async function start(
  name: string,
  command: string[],
  port: number,
  method: string,
): Promise<Node> {
  const url = `http://127.0.0.1:${port}`;
  mkdirSync(DATA, { recursive: true });
  const log = join(DATA, `${name}.log`);
  const child = Bun.spawn(command, {
    cwd: DATA,
    stdout: Bun.file(log),
    stderr: Bun.file(join(DATA, `${name}.err`)),
  });
  const stop = async () => {
    child.kill();
    await child.exited;
  };
  const answers = () =>
    fetch(url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method }),
    })
      .then((r) => r.json() as Promise<{ result?: unknown }>)
      .then(
        (r) => r.result !== undefined,
        () => false,
      );
  for (let i = 0; !(await answers()); i++) {
    if (i > 300 || child.exitCode !== null) {
      await stop();
      throw new Error(`${name} did not start, see ${log}`);
    }
    await Bun.sleep(200);
  }
  return { url, stop };
}

/** The rules of Sepolia. A block a second, and final two blocks later instead of sixty-four. */
export async function anvil(): Promise<Node> {
  const port = await free();
  return start(
    "anvil",
    [
      "anvil",
      "--port",
      `${port}`,
      "--hardfork",
      "amsterdam",
      "--block-time",
      "1",
      "--slots-in-an-epoch",
      "1",
    ],
    port,
    "eth_chainId",
  );
}

/** With our program already in it, at the address the deployment expects. */
export async function solana(): Promise<Node> {
  const port = await freePair();
  const vault = join(REPOSITORY, "vaults/solana");
  const program = readFileSync(join(vault, "program-id.txt"), "utf8").trim();
  // Ports for the parts of the validator that no test talks to.
  const first = 20_000 + Math.floor(Math.random() * 20_000);
  return start(
    "solana",
    [
      "solana-test-validator",
      "--reset",
      "--quiet",
      "--ledger",
      join(DATA, "solana-ledger"),
      "--bind-address",
      "127.0.0.1",
      "--rpc-port",
      `${port}`,
      "--faucet-port",
      `${await free()}`,
      "--gossip-port",
      `${await free()}`,
      "--dynamic-port-range",
      `${first}-${first + 50}`,
      "--bpf-program",
      program,
      join(vault, "vault.so"),
    ],
    port,
    // Answers with an error until the first block.
    "getLatestBlockhash",
  );
}

export async function starknet(): Promise<Node> {
  const port = await free();
  return start(
    "starknet",
    ["starknet-devnet", "--port", `${port}`],
    port,
    "starknet_chainId",
  );
}
