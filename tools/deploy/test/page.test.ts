import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const read = (name: string) =>
  readFileSync(
    new URL(`../../../deployments/${name}`, import.meta.url),
    "utf8",
  );

test("the page for people names the addresses that the programs use", () => {
  const { contracts, asset } = JSON.parse(read("testnet.json")) as Record<
    "contracts" | "asset",
    Record<string, string>
  >;
  const current = read("README.md").split("## Earlier deployments")[0];
  for (const id of [...Object.values(contracts), ...Object.values(asset)]) {
    expect(current).toContain(id);
  }
});
