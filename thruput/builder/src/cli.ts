/**
 * bun src/cli.ts TRANSACTION --escrow C... [--quorum 2] [--validator G...]...
 *     [--rpc URL] [--archive URL] [--passphrase TEXT]
 *
 * Prints the locks of a Stellar transaction and the calls that pay them on Thruput, in order, as JSON. It sends nothing.
 * `thruput call ADDRESS ENTRYPOINT CALLDATA` sends one.
 */
import { parseArgs } from "node:util";

import { build } from "./build.ts";
import { TESTNET } from "./stellar.ts";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    escrow: { type: "string" },
    quorum: { type: "string", default: "2" },
    validator: { type: "string", multiple: true },
    rpc: { type: "string", default: TESTNET.rpc },
    archive: { type: "string", default: TESTNET.archive },
    passphrase: { type: "string", default: TESTNET.passphrase },
  },
});
const hash = positionals[0]?.toLowerCase();
if (!hash || !/^[0-9a-f]{64}$/.test(hash) || !values.escrow) {
  console.error("usage: cli.ts TRANSACTION --escrow C... [--quorum 2]");
  process.exit(2);
}
const { rpc, archive, passphrase, escrow, validator } = values;
const built = await build({ rpc, archive, passphrase }, hash, {
  escrow,
  quorum: Number(values.quorum),
  validators: validator,
}).catch((error: Error) => {
  console.error(error.message);
  process.exit(1);
});
console.log(JSON.stringify(built, null, 2));
