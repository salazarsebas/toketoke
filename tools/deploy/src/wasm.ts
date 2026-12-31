/** The contracts as they are deployed: built here, or taken from a release. */
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

import { contract, hash, type xdr } from "@stellar/stellar-sdk";

export const CONTRACTS = [
  "guardian_registry",
  "bitcoin_client",
  "issuer",
  "bridge",
] as const;
export type ContractName = (typeof CONTRACTS)[number];

export interface Wasm {
  code: Buffer;
  hash: Buffer;
  /** Constructor arguments by name, encoded after the contract's own interface. */
  constructorArgs(args: Record<string, unknown>): xdr.ScVal[];
  /** Arguments of any other function. */
  args(fn: string, args: Record<string, unknown>): xdr.ScVal[];
}

export async function build(repository: string): Promise<string> {
  const target =
    process.env.CARGO_TARGET_DIR ??
    join(homedir(), ".cache/toketoke/target-e2e");
  const command = [
    "stellar",
    "contract",
    "build",
    "--locked",
    "--manifest-path",
  ];
  const child = Bun.spawn(
    [...command, join(repository, "contracts/Cargo.toml")],
    {
      env: { ...process.env, CARGO_TARGET_DIR: target },
      stdout: "inherit",
      stderr: "inherit",
    },
  );
  if ((await child.exited) !== 0) throw new Error("the contracts do not build");
  return join(target, "wasm32v1-none/release");
}

export function load(directory: string): Record<ContractName, Wasm> {
  const read = (name: ContractName): Wasm => {
    const code = readFileSync(join(directory, `${name}.wasm`));
    const spec = contract.Spec.fromWasm(code);
    return {
      code,
      hash: Buffer.from(hash(code)),
      constructorArgs: (args) => spec.funcArgsToScVals("__constructor", args),
      args: (fn, args) => spec.funcArgsToScVals(fn, args),
    };
  };
  return Object.fromEntries(
    CONTRACTS.map((name) => [name, read(name)]),
  ) as Record<ContractName, Wasm>;
}

/**
 * What goes to the public network has to be what everybody can build again from
 * the source: the files that contracts/hashes.txt records and CI compares.
 */
export function checkRecorded(
  wasm: Record<ContractName, Pick<Wasm, "hash">>,
  hashes: string,
): void {
  const recorded = new Set(hashes.split("\n").map((line) => line.trim()));
  for (const name of CONTRACTS) {
    if (!recorded.has(`${wasm[name].hash.toString("hex")}  ${name}.wasm`)) {
      throw new Error(
        `${name}.wasm is not the file that contracts/hashes.txt records. Build the files with ci/build-contracts.sh --out <dir>`,
      );
    }
  }
}
