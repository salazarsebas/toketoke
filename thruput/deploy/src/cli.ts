/**
 * bun src/cli.ts lab|testnet [--fresh] [--artifacts DIR] [--wasm-dir DIR] [--record FILE]
 *
 * Makes the route to Thruput beside the others, which `tools/deploy` made before: it takes their guardians, council and
 * treasury from `deployments/<network>.json` and adds `thruput` to that file. THRUPUT_RPC_URL names the node.
 *
 * Needs what `thruput build` made for `client` and `bridge`.
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

import { Networks } from "@stellar/stellar-sdk";
import { FUTURENET_RPC_URL } from "@thruputchain/client";

import { Keys } from "../../../tools/deploy/src/keys.ts";
import { Chain } from "../../../tools/deploy/src/stellar.ts";
import { build, checkRecorded } from "../../../tools/deploy/src/wasm.ts";
import { TESTNET } from "../../builder/src/stellar.ts";
import { connect } from "../../relay/src/thruput.ts";
import { deploy, loadEscrow } from "./deploy.ts";

const repository = resolve(import.meta.dir, "../../..");
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    fresh: { type: "boolean", default: false },
    artifacts: {
      type: "string",
      default: join(
        process.env.CARGO_TARGET_DIR ?? join(repository, "thruput/target"),
        "thruput",
      ),
    },
    "wasm-dir": { type: "string" },
    record: { type: "string" },
  },
});
const [name] = positionals;
if (name !== "lab" && name !== "testnet") {
  console.error("usage: cli.ts lab|testnet [--fresh] [--artifacts DIR]");
  process.exit(2);
}
interface Base {
  stellar: { passphrase: string; rpc: string };
  contracts: { guardian_registry: string };
  accounts: {
    council: string;
    treasury: string;
    operators: string[];
    cosigners: string[];
  };
  routes?: { contracts: { cosigners: string } }[];
}
const file = values.record ?? join(repository, "deployments", `${name}.json`);
if (!existsSync(file))
  throw new Error(`${file} is not there: run tools/deploy first`);
const record = JSON.parse(readFileSync(file, "utf8")) as Base;
const cosigners = record.routes?.[0]?.contracts.cosigners;
if (!cosigners)
  throw new Error(
    `${file} has no registry of co-signers: deploy another route first`,
  );
if (record.stellar.passphrase !== String(Networks.TESTNET))
  throw new Error("the client on Thruput can only believe Stellar's testnet");

const escrow = loadEscrow(
  join(values["wasm-dir"] ?? (await build(repository)), "escrow.wasm"),
);
if (name === "testnet")
  checkRecorded<"escrow">(
    { escrow },
    readFileSync(join(repository, "contracts/hashes.txt"), "utf8"),
    ["escrow"],
  );
const rpc = process.env.THRUPUT_RPC_URL ?? FUTURENET_RPC_URL;
const thruput = await deploy({
  chain: new Chain({
    rpcUrl: record.stellar.rpc,
    passphrase: record.stellar.passphrase,
    friendbotUrl:
      process.env.STELLAR_FRIENDBOT_URL ?? "https://friendbot.stellar.org",
  }),
  archive: TESTNET.archive,
  thruput: { client: await connect(rpc), rpc },
  keys: new Keys(name),
  base: {
    operators: record.contracts.guardian_registry,
    cosigners,
    council: record.accounts.council,
    treasury: record.accounts.treasury,
    watchers: [...record.accounts.operators, ...record.accounts.cosigners],
  },
  escrow,
  artifacts: values.artifacts,
  fresh: values.fresh,
});
writeFileSync(file, `${JSON.stringify({ ...record, thruput }, null, 2)}\n`);
console.log(`written ${file}`);
