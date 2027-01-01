import {
  cpSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { Address, StrKey, xdr } from "@stellar/stellar-sdk";
/**
 * bun test/node.ts
 *
 * Takes the builder's calls to a local Thruput node, with the artifacts that `thruput build` made: what testnet signed, and
 * a lock that our own Stellar made up. Prints the gas of each. Starts a node of its own on a free port and stops it.
 *
 * Needs `thruput` in the PATH. Artifacts are looked for in $CARGO_TARGET_DIR/thruput, or ../target/thruput.
 */
import { spawn, spawnSync, type Subprocess } from "bun";

import { bringLedger, type Call, mint } from "../src/calls.ts";
import { number } from "../src/cxs.ts";
import { cuts, findLocks, sha256 } from "../src/stellar.ts";

const root = resolve(import.meta.dir, "../..");
const artifacts = join(
  process.env.CARGO_TARGET_DIR ?? join(root, "target"),
  "thruput",
);
const folder = mkdtempSync(join(tmpdir(), "thruput-node-"));
const environment = { ...process.env, XDG_CONFIG_HOME: join(folder, "config") };
const port = await new Promise<number>((done) => {
  const server = createServer().listen(0, "127.0.0.1", () => {
    const { port } = server.address() as { port: number };
    server.close(() => done(port));
  });
});
const rpcUrl = `http://127.0.0.1:${port}`;

type Receipt = {
  execution: { result: string; abortData?: string };
  gasUsed: string;
  address?: string;
  blockHeight?: string;
};

function command(...parts: string[]): string[] {
  return ["thruput", ...parts, "--profile", "local", "--yes"].concat(
    "--non-interactive",
    "--json",
  );
}

type Details = { details?: { lastStatus?: { status: string } } };
const details = (error: unknown) => (error as Details | undefined)?.details;

/** The output of a command, also when the transaction failed. */
function read(stdout: string, stderr: string): Receipt {
  const line = (stdout.trim() || stderr.trim()).split("\n").at(-1)!;
  const parsed = JSON.parse(line) as { data?: Receipt; error?: unknown };
  const data = parsed.data;
  // Left out of the block, because another one wrote the same. It would have to be sent again.
  const status = details(parsed.error)?.lastStatus?.status;
  if (!data?.execution && status === "retry")
    return { execution: { result: status }, gasUsed: "0" };
  if (!data?.execution)
    throw new Error(line.replace(/"0x[0-9a-f]{99,}"/g, "...").slice(0, 2000));
  return data;
}

function thruput(...parts: string[]): Receipt {
  return runAs(environment, ...parts);
}

function runAs(env: NodeJS.ProcessEnv, ...parts: string[]): Receipt {
  const done = spawnSync(command(...parts), { cwd: folder, env });
  return read(done.stdout.toString(), done.stderr.toString());
}

function plain(...parts: string[]): string {
  const done = spawnSync(["thruput", ...parts, "--non-interactive"], {
    cwd: folder,
    env: environment,
  });
  if (done.exitCode !== 0) throw new Error(done.stderr.toString());
  return done.stdout.toString();
}

async function rpc<T>(method: string, params: object): Promise<T> {
  const response = await fetch(rpcUrl, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const body = (await response.json()) as { result: T; error?: unknown };
  if (body.error) throw new Error(JSON.stringify(body.error));
  return body.result;
}

function check(ok: boolean, what: string) {
  if (!ok) throw new Error(`failed: ${what}`);
  console.log(`ok: ${what}`);
}

/** Of the client. */
const PRICES = { since: "0", ledger: "26000", reading: "29000" };
const GAS = ["--gas-limit", "900000000"];
const address: Record<Call["contract"], string> = { client: "", bridge: "" };

function send(call: Call, wallet = "anna"): Receipt {
  const receipt = thruput(
    ...["call", address[call.contract], call.entrypoint, call.calldata],
    ...["--wallet", wallet, ...GAS],
  );
  const size = (call.calldata.length - 2) / 2;
  const { execution, gasUsed } = receipt;
  console.log(
    `  ${call.contract}.${call.method}, ${size} bytes: ${execution.result} ${execution.abortData ?? ""} ${gasUsed} gas`,
  );
  return receipt;
}

function deploy(name: Call["contract"], settings: object): string {
  const receipt = thruput(
    ...["deploy", "--artifact"],
    join(artifacts, `toketoke_thruput_${name}.rv32a`),
    ...["--alias", name, "--fund", "100", "--init", "set_up"],
    ...[
      "--init-arg",
      JSON.stringify(settings),
      "--init-gas-limit",
      "100000000",
    ],
  );
  check(
    receipt.execution.result === "return",
    `deployed and set up ${name} in one transaction`,
  );
  return receipt.address!;
}

/** Thruput's coin, a contract with the number 1. */
const COIN = `${"1".repeat(31)}2`;
/**
 * Our contracts take what an entry costs from who creates it. A test of many calls allows enough for all of them. What the
 * relay does, in `relay/src/paying.ts`, would need its wallet here.
 */
function allow(contract: string, wallet = "anna", env = environment) {
  const entrypoint = sha256(Buffer.from("ERC20::0.1::adjust_allowance"));
  const receipt = runAs(
    env,
    ...["call", COIN, `0x${entrypoint.subarray(0, 8).toString("hex")}`],
    `0x${Buffer.concat([base58(contract), number(0), number(10_000_000)]).toString("hex")}`,
    ...["--wallet", wallet, ...GAS],
  );
  check(returned(receipt), "an allowance of the coin");
}

const returned = (receipt: Receipt) => receipt.execution.result === "return";
/** An exception ends with the number of the error. */
const aborted = (receipt: Receipt, error: number) =>
  receipt.execution.result === "abort" &&
  receipt.execution.abortData?.slice(-2) ===
    error.toString(16).padStart(2, "0");

let node: Subprocess | undefined;
try {
  writeFileSync(
    join(folder, "thruput.toml"),
    '[profile.local]\nnetwork = "local"\n',
  );
  plain("keys", "generate", "anna");
  plain("keys", "generate", "ben");
  plain("config", "use", "local", "--project");
  for (const name of ["anna", "ben"])
    plain("wallet", "create", "--key", name, "--profile", "local", "--yes");
  node = spawn(
    ["thruput", "node", "--port", String(port), "--key", "anna"].concat(
      "--initial-account-tokens",
      "100000",
      "--non-interactive",
    ),
    { cwd: folder, env: environment, stdout: "ignore", stderr: "ignore" },
  );
  for (let i = 0; ; i++) {
    try {
      await rpc("getChainTip", {});
      break;
    } catch (error) {
      if (i === 120) throw error;
      await Bun.sleep(500);
    }
  }

  // What the validators of testnet signed, and the largest set we found.
  const file = (name: string) => readFileSync(join(root, "fixtures", name));
  const statements = (name: string) =>
    [0, 1, 2].map((i) => file(`${name}/statement-${i}.xdr`));
  const testnet = sha256(Buffer.from("Test SDF Network ; September 2015"));
  const hex = (bytes: Uint8Array) => `0x${Buffer.from(bytes).toString("hex")}`;
  address.client = deploy("client", {
    network: hex(testnet),
    quorum: 2,
    validators: statements("real")
      .map((s) => hex(s.subarray(4, 36)))
      .sort(),
    ...PRICES,
  });
  // The coin's own contract pays for allowances that stay, and has nothing on a new node.
  thruput("transfer", COIN, "0.1");
  allow(address.client);
  for (const [name, signatures] of [
    ["real", 2],
    ["real", 3],
    ["large", 2],
  ] as const) {
    const header = file(`${name}/header.xdr`);
    const sequence = xdr.LedgerHeader.fromXDR(header).ledgerSeq;
    const calls = bringLedger(
      sequence,
      header,
      statements(name).slice(0, signatures),
      file(`${name}/set.xdr`),
    );
    check(
      calls.every((call) => returned(send(call))),
      `a ledger of testnet, ${signatures} signatures, a set of ${file(`${name}/set.xdr`).length} bytes`,
    );
  }

  // A ledger of our own, with two locks for Anna in it.
  const { data } = JSON.parse(plain("keys", "ls", "--json")) as {
    data: { keys: { name: string; address: string }[] };
  };
  const recipient = base58(data.keys.find((k) => k.name === "anna")!.address);
  const made = spawnSync(
    ["cargo", "run", "--quiet", "-p", "toketoke-thruput-tests"].concat(
      "--example",
      "locks",
      recipient.toString("hex"),
    ),
    { cwd: root, env: process.env },
  );
  if (made.exitCode !== 0) throw new Error(made.stderr.toString());
  const ours = JSON.parse(made.stdout.toString()) as Record<string, string> & {
    sequence: number;
    quorum: number;
    validators: string[];
    statements: string[];
  };
  const bytes = (text: string) => Buffer.from(text, "hex");
  address.client = deploy("client", {
    network: `0x${ours.network}`,
    quorum: ours.quorum,
    validators: ours.validators.map((key) => `0x${key}`),
    ...PRICES,
  });
  allow(address.client);
  const xlm = (amount: number) => String(amount * 10_000_000);
  address.bridge = deploy("bridge", {
    client: address.client,
    escrow: `0x${ours.escrow}`,
    unpayable: [],
    minimum: xlm(2),
    maximum: xlm(1000),
    burst: xlm(1000),
    per_day: xlm(2400),
    ceiling: xlm(10000),
    smallest: xlm(1),
    deposits: {
      paid: "25000",
      balance: "25000",
      burn: "26000",
      reading: "29000",
      allowance: "25000",
    },
  });
  allow(address.bridge);
  const ledger = bringLedger(
    ours.sequence,
    bytes(ours.header!),
    ours.statements.slice(0, 2).map(bytes),
    bytes(ours.set!),
  );
  const escrow = Address.contract(bytes(ours.escrow!)).toString();
  check(StrKey.isValidContract(escrow), "the escrow has an address");
  const locks = findLocks(bytes(ours.outcome!), escrow);
  check(
    locks.map((lock) => lock.units).join() === `${xlm(5)},${xlm(7)}` &&
      locks.every((lock) => lock.recipient === recipient.toString("hex")),
    "the builder finds both locks",
  );
  const proof = {
    sequence: ours.sequence,
    transaction: bytes(ours.transaction!),
    results: bytes(ours.results!),
    cuts: cuts(xdr.TransactionResultSet.fromXDR(bytes(ours.results!))),
    outcome: bytes(ours.outcome!),
    indexes: locks.map((lock) => lock.index),
  };
  const [first, second] = mint(proof);
  check(aborted(send(first!), 4), "no mint before the ledger is known");
  check(
    ledger.every((call) => returned(send(call))),
    "a ledger of our own",
  );

  // Two transactions with the same proof in one block. On this node blocks come only when we want them.
  thruput("transfer", "ben", "1000");
  // The CLI signs with one default key, so Ben has a configuration of his own.
  const bens = { ...environment, XDG_CONFIG_HOME: join(folder, "ben") };
  cpSync(environment.XDG_CONFIG_HOME, bens.XDG_CONFIG_HOME, {
    recursive: true,
  });
  spawnSync(["thruput", "keys", "use", "ben"], { cwd: folder, env: bens });
  allow(address.bridge, "ben", bens);
  await rpc("dev_setBlockDriver", { mode: "manual" });
  const both = ["anna", "ben"].map((wallet) => {
    const call = ["call", address.bridge, first!.entrypoint, first!.calldata];
    const process = spawn(command(...call, "--wallet", wallet, ...GAS), {
      cwd: folder,
      env: wallet === "ben" ? bens : environment,
      stdout: "pipe",
      stderr: "pipe",
    });
    return Promise.all([
      new Response(process.stdout).text(),
      new Response(process.stderr).text(),
    ]).then(([out, error]) => read(out, error));
  });
  await Bun.sleep(5000);
  const done = Promise.all(both);
  let waiting = true;
  void done.finally(() => (waiting = false));
  while (waiting) {
    await rpc("dev_produceBlock", {});
    await Bun.sleep(1000);
  }
  const [one, two] = await done;
  console.log("  ", JSON.stringify([one!.execution, two!.execution]));
  check(
    [one!, two!].filter(returned).length === 1 &&
      [one!, two!].some((receipt) => receipt.execution.result === "retry"),
    "of two mints in one block one is included and one is left out",
  );
  await rpc("dev_setBlockDriver", { mode: "instant" });
  check(aborted(send(first!), 9), "the proof does not work again");

  // The other lock, with the results in pieces.
  const pieces = mint(proof, 250);
  check(pieces.length > 3, `results in ${pieces.length - 2} pieces`);
  const receipts = pieces.map((call) => send(call));
  check(
    receipts.slice(0, -2).every(returned) &&
      aborted(receipts.at(-2)!, 9) &&
      returned(receipts.at(-1)!),
    "the second lock is paid with them, the first is not paid again",
  );
  check(aborted(send(second!), 9), "nor is the second");
} finally {
  node?.kill();
  await node?.exited;
  rmSync(folder, { recursive: true, force: true });
}

/** The addresses of Thruput are base58. */
function base58(text: string): Buffer {
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  let value = 0n;
  for (const letter of text)
    value = value * 58n + BigInt(letters.indexOf(letter));
  return Buffer.from(value.toString(16).padStart(64, "0"), "hex");
}
