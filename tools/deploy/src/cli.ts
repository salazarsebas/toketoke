/**
 * bun tools/deploy/src/cli.ts lab|testnet [--fresh] [--bitcoin-rpc URL]
 *     [--wasm-dir DIR] [--output FILE]
 */
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { Networks } from "@stellar/stellar-sdk";

import { bitcoind, esplora } from "./bitcoin.ts";
import { ENVIRONMENTS } from "./config.ts";
import { deploy } from "./deploy.ts";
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
  },
});
const [name] = positionals;
if (name !== "lab" && name !== "testnet") {
  console.error(
    "usage: cli.ts lab|testnet [--fresh] [--bitcoin-rpc URL] [--wasm-dir DIR]",
  );
  process.exit(2);
}
const environment = ENVIRONMENTS[name];

// Both environments live on testnet unless a local network is named. There is no mainnet.
const network = {
  rpcUrl: process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org",
  passphrase: process.env.STELLAR_PASSPHRASE ?? Networks.TESTNET,
  friendbotUrl:
    process.env.STELLAR_FRIENDBOT_URL ?? "https://friendbot.stellar.org",
};
if (network.passphrase === String(Networks.PUBLIC))
  throw new Error("this tool does not deploy to mainnet");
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
