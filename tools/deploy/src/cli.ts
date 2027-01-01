/**
 * bun tools/deploy/src/cli.ts lab|testnet [--fresh] [--bitcoin-rpc URL]
 *     [--wasm-dir DIR] [--output FILE]
 * bun tools/deploy/src/cli.ts fees lab|testnet [--room N]
 * bun tools/deploy/src/cli.ts set-fees lab|testnet <asset> <min_in> <min_out>
 */
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { Networks } from "@stellar/stellar-sdk";

import { bitcoind, esplora } from "./bitcoin.ts";
import { ENVIRONMENTS, GROUPS } from "./config.ts";
import { deploy } from "./deploy.ts";
import { propose, setFees } from "./fees.ts";
import { Keys } from "./keys.ts";
import { Chain } from "./stellar.ts";
import { build, checkRecorded, CONTRACTS, load } from "./wasm.ts";

const repository = resolve(import.meta.dir, "../../..");
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    fresh: { type: "boolean", default: false },
    "bitcoin-rpc": { type: "string" },
    "wasm-dir": { type: "string" },
    output: { type: "string" },
    /** How many times the price of gas may multiply before a fee no longer pays for it. */
    room: { type: "string", default: "3" },
  },
});
const command =
  positionals[0] === "fees" || positionals[0] === "set-fees"
    ? positionals.shift()
    : "deploy";
const [name, ...rest] = positionals;
if (name !== "lab" && name !== "testnet") {
  console.error(
    [
      "usage: cli.ts lab|testnet [--fresh] [--bitcoin-rpc URL] [--wasm-dir DIR]",
      "       cli.ts fees lab|testnet [--room N]",
      "       cli.ts set-fees lab|testnet <asset> <min_in> <min_out>",
    ].join("\n"),
  );
  process.exit(2);
}
const environment = ENVIRONMENTS[name];

if (command === "fees") {
  if (!environment.routes.length)
    throw new Error("name a node: ETH_RPC_URL, SOL_RPC_URL or STRK_RPC_URL");
  const room = BigInt(values.room);
  console.log(`units of the token, with room for a price ${room} times higher`);
  for (const route of environment.routes) {
    const { asset, cost, min_in, min_out, fits } = await propose(route, room);
    console.log(
      `${asset}: a sweep costs ${cost.sweep}, a release ${cost.release}. ` +
        `Propose min_in ${min_in}, min_out ${min_out}` +
        (fits ? "" : `: above the ceiling of ${route.rules.fee_ceiling}`),
    );
  }
  process.exit(0);
}

// Both environments live on testnet unless a local network is named. There is no mainnet.
const network = {
  rpcUrl: process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org",
  passphrase: process.env.STELLAR_PASSPHRASE ?? Networks.TESTNET,
  friendbotUrl:
    process.env.STELLAR_FRIENDBOT_URL ?? "https://friendbot.stellar.org",
};
if (network.passphrase === String(Networks.PUBLIC))
  throw new Error("this tool does not deploy to mainnet");

if (command === "set-fees") {
  const [asset, ...fees] = rest;
  const keys = new Keys(name);
  const state = JSON.parse(readFileSync(keys.path("state"), "utf8")) as {
    routes?: Record<string, { contracts: { gateway: string } }>;
  };
  const gateway = state.routes?.[asset ?? ""]?.contracts.gateway;
  if (!gateway || fees.length !== 2)
    throw new Error(
      `set-fees ${name} <asset> <min_in> <min_out>, with a deployed asset: ${Object.keys(state.routes ?? {}).join(", ")}`,
    );
  const council = {
    account: keys.stellar("council").publicKey(),
    signers: Array.from({ length: GROUPS.operators.threshold }, (_, i) =>
      keys.stellar(`operator-${i + 1}.stellar`),
    ),
  };
  const [min_in, min_out] = fees.map(BigInt);
  const done = await setFees(
    new Chain(network),
    gateway,
    council,
    min_in!,
    min_out!,
  );
  if (done === "unchanged") console.log("these fees are set or announced");
  process.exit(0);
}
const horizonUrl =
  process.env.STELLAR_HORIZON_URL ??
  (network.passphrase === String(Networks.TESTNET)
    ? "https://horizon-testnet.stellar.org"
    : undefined);

const node = values["bitcoin-rpc"] ?? process.env.BITCOIN_RPC_URL;
if (name === "lab" && !node)
  throw new Error("lab needs --bitcoin-rpc, a regtest node");
const bitcoin =
  name === "lab" ? [bitcoind(node!)] : environment.esplora.map(esplora);

const wasm = load(values["wasm-dir"] ?? (await build(repository)));
if (name === "testnet") {
  const hashes = join(repository, "contracts/hashes.txt");
  checkRecorded<keyof typeof wasm>(
    wasm,
    readFileSync(hashes, "utf8"),
    environment.routes.length ? [...CONTRACTS, "gateway"] : CONTRACTS,
  );
}

await deploy({
  environment,
  chain: new Chain(network),
  horizonUrl,
  bitcoin,
  wasm,
  output: values.output ?? join(repository, "deployments", `${name}.json`),
  fresh: values.fresh,
});
