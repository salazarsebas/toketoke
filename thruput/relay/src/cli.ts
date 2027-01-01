/**
 * bun src/cli.ts --key FILE [--record ../../deployments/testnet.json] [--transaction HASH]
 *     [--waiting FILE] [--thruput-rpc URL] [--stellar-rpc URL] [--archive URL]
 *
 * Proves every lock of the escrow on Thruput, until it is stopped. With `--transaction` only those of that one, which has to
 * be in the file of the locks that wait, or the Stellar RPC has to remember it still. That file is beside the key if
 * `--waiting` names no other, and a restart goes on from it. The key pays with Thruput's coin. It can do nothing else here.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { parseArgs } from "node:util";

import { TESTNET } from "../../builder/src/stellar.ts";
import { Relay } from "./relay.ts";
import { address, connect, reason, wallet } from "./thruput.ts";

const { values } = parseArgs({
  options: {
    key: { type: "string" },
    record: {
      type: "string",
      default: resolve(import.meta.dir, "../../../deployments/testnet.json"),
    },
    transaction: { type: "string" },
    waiting: { type: "string" },
    "thruput-rpc": { type: "string" },
    "stellar-rpc": { type: "string" },
    archive: { type: "string", default: TESTNET.archive },
  },
});
if (!values.key) {
  console.error("usage: cli.ts --key FILE [--record FILE]");
  process.exit(2);
}
const ROUND = 30_000;
const json = (path: string): unknown => JSON.parse(readFileSync(path, "utf8"));
const record = json(values.record) as {
  stellar: { passphrase: string; rpc: string };
  thruput?: { rpc: string; bridge: string };
};
if (!record.thruput)
  throw new Error(`${values.record} names no bridge on Thruput`);
const client = await connect(values["thruput-rpc"] ?? record.thruput.rpc);
const relay = await Relay.open({
  client,
  wallet: wallet(client, (json(values.key) as { key: string }).key),
  bridge: address(record.thruput.bridge),
  file:
    values.waiting ??
    `${values.key}-locks-${record.thruput.bridge.slice(0, 8)}`,
  stellar: {
    passphrase: record.stellar.passphrase,
    rpc: values["stellar-rpc"] ?? record.stellar.rpc,
    archive: values.archive,
  },
});
if (values.transaction) {
  const later = await relay.pay(values.transaction.toLowerCase());
  console.log(later ?? "all locks are paid");
  process.exit(later ? 1 : 0);
}
for (;;) {
  await relay.round().catch((error: unknown) => console.error(reason(error)));
  await Bun.sleep(ROUND);
}
