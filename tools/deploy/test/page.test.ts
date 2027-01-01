import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { NETWORKS } from "../src/config.ts";
import type { RouteRecord } from "../src/routes.ts";

const read = (name: string) =>
  readFileSync(
    new URL(`../../../deployments/${name}`, import.meta.url),
    "utf8",
  );

test("the routes are in the order in which the website shows them", () => {
  const { routes } = JSON.parse(read("testnet.json")) as {
    routes: Pick<RouteRecord, "asset">[];
  };
  const order = NETWORKS.map(({ asset }) => asset as string);
  const assets = routes.map(({ asset }) => asset);
  expect(assets).toEqual(order.filter((asset) => assets.includes(asset)));
});

test("the page for people names the addresses that the programs use", () => {
  const { contracts, asset, routes, thruput } = JSON.parse(
    read("testnet.json"),
  ) as {
    contracts: Record<string, string>;
    asset: Record<string, string>;
    routes: Pick<RouteRecord, "contracts" | "token_asset" | "vault_address">[];
    thruput: {
      contracts: Record<string, string>;
      client_address: string;
      bridge_address: string;
    };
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
    thruput.contracts.escrow!,
    thruput.client_address,
    thruput.bridge_address,
  ]) {
    expect(current).toContain(id);
  }
});
