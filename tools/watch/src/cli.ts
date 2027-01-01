// bun src/cli.ts           reads the networks and compares. Exit code 0 the same, 2 different, 1 could not read.
// bun src/cli.ts --json    the same, for a program.
// bun src/cli.ts --write   records what was read, after somebody looked at what differs.

import { net } from "./read.ts";
import {
  type Deployment,
  exitCode,
  type Networks,
  record,
  table,
  watch,
} from "./watch.ts";

const root = new URL("../../../deployments/", import.meta.url);
const file = new URL("networks.json", root);

async function main(args: string[]): Promise<number> {
  const unknown = args.filter((a) => a !== "--json" && a !== "--write");
  if (unknown.length) throw new Error(`unknown argument ${unknown[0]}`);
  const recorded = (await Bun.file(file).json()) as Networks;
  const deployment = (await Bun.file(
    new URL("testnet.json", root),
  ).json()) as Deployment;
  const results = await watch(recorded, deployment, net());
  const code = exitCode(results);
  const at = new Date().toISOString();
  console.log(
    args.includes("--json")
      ? JSON.stringify(
          { checked_at: at, exit: code, networks: results },
          null,
          2,
        )
      : table(results),
  );
  if (args.includes("--write"))
    await Bun.write(
      file,
      `${JSON.stringify(record(recorded, results, at), null, 2)}\n`,
    );
  return code;
}

process.exitCode = await main(process.argv.slice(2)).catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : error);
  return 1;
});
