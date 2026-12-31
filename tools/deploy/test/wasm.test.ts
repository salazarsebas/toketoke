import { expect, test } from "bun:test";

import { checkRecorded, type ContractName, CONTRACTS } from "../src/wasm.ts";

const files = Object.fromEntries(
  CONTRACTS.map((name, i) => [name, { hash: Buffer.alloc(32, i + 1) }]),
) as Record<ContractName, { hash: Buffer }>;
const recorded = CONTRACTS.map(
  (name) => `${files[name].hash.toString("hex")}  ${name}.wasm`,
);

test("only recorded files go to the public network", () => {
  expect(() => checkRecorded(files, `${recorded.join("\n")}\n`)).not.toThrow();
  const without = recorded.filter((line) => !line.endsWith("  bridge.wasm"));
  expect(() => checkRecorded(files, without.join("\n"))).toThrow("bridge.wasm");
  // The hash of one contract under the name of another does not count.
  const swapped = recorded.map((line) => line.replace("issuer", "bridge"));
  expect(() => checkRecorded(files, swapped.join("\n"))).toThrow();
});
