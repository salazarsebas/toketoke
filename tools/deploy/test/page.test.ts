import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import type { RouteRecord } from "../src/routes.ts";

const read = (name: string) =>
  readFileSync(
    new URL(`../../../deployments/${name}`, import.meta.url),
    "utf8",
  );

test("the page for people names the addresses that the programs use", () => {
  const { contracts, asset, routes } = JSON.parse(read("testnet.json")) as {
    contracts: Record<string, string>;
    asset: Record<string, string>;
    routes: Pick<RouteRecord, "contracts" | "token_asset" | "vault_address">[];
  };
  const current = read("README.md").split("## Earlier deployments")[0];
  for (const id of [
    ...Object.values(contracts),
    ...Object.values(asset),
    ...routes.flatMap((r) => [
      ...Object.values(r.contracts),
      r.token_asset,
      r.vault_address,
    ]),
  ]) {
    expect(current).toContain(id);
  }
});
