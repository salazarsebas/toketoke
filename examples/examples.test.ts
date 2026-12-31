// Runs the examples against the stand-in. The withdrawal needs a real ledger, so it is only
// type checked.
import { expect, test } from "bun:test";

import { BRIDGE, REFUND, USER } from "../packages/sdk/test/fixtures.ts";
import { start } from "../packages/sdk/test/mock.ts";

async function run(
  script: string,
  args: string[],
  url: string,
): Promise<string> {
  const env = {
    ...process.env,
    API_URL: url,
    RPC_URL: `${url}/rpc`,
    BRIDGE_ID: BRIDGE,
  };
  const child = Bun.spawn(["bun", `${import.meta.dir}/${script}`, ...args], {
    env: { ...env, STELLAR_RECIPIENT: USER, BTC_REFUND: REFUND },
    stderr: "inherit",
  });
  return new Response(child.stdout).text();
}

test("a deposit, and the same address without our server", async () => {
  const api = await start();
  const out = await run("deposit.ts", [], api.url);
  expect(out).toContain("completed");
  const address = /to (tb1q\w+)/.exec(out)![1]!;
  // The mock numbers its transfers and uses the number as the salt.
  expect(
    await run("check-address.ts", [USER, REFUND, "1", address], api.url),
  ).toContain("MATCH");
  api.stop();
}, 30_000);
