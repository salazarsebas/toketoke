import { describe, expect, test } from "bun:test";

import { base58 } from "@scure/base";

import {
  checkProgram,
  derive,
  settings,
  solana,
  vaultAddress,
} from "../src/vaults/solana.ts";

const program = Buffer.from(
  base58.decode("Dft9afB6SAwRsXtWNzkZfA6WyTUH5EZjGxDrQF2jfTjv"),
);

describe("solana vault", () => {
  test("derives addresses like the solana tool", () => {
    // From `solana find-program-derived-address`.
    const address = derive(
      [Buffer.from("vault"), Buffer.alloc(32, 1)],
      program,
    );
    expect(base58.encode(address)).toBe(
      "8BNdGZszABc6xYFGnZVmgftYoQaN18Ybs1DGyxbGxLF5",
    );
  });

  test("writes the settings as the program reads them", () => {
    const stored = settings(Buffer.alloc(32, 1), {
      stellar: Buffer.alloc(32, 2),
      gateway: Buffer.alloc(32, 3),
      operators: [Buffer.alloc(20, 4)],
      operatorQuorum: 1,
      cosigners: [Buffer.alloc(20, 5)],
      cosignerQuorum: 1,
      recovery: [Buffer.alloc(20, 6)],
      recoveryQuorum: 1,
      minimum: 6n,
      maximum: 7n,
      burst: 8n,
      perDay: 9n,
      quiet: 10n,
      delay: 11n,
    });
    expect(stored.length).toBe(96 + 48 + 6 + 60);
    expect(stored.readBigUInt64LE(96)).toBe(6n);
    expect(stored.readBigUInt64LE(136)).toBe(11n);
    expect([...stored.subarray(144, 151)]).toEqual([1, 1, 1, 1, 1, 1, 4]);
    expect(vaultAddress(stored, program).length).toBe(32);
  });

  test("refuses a program that can still be changed", async () => {
    const upgradeable = "BPFLoaderUpgradeab1e11111111111111111111111";
    // A node that knows a program and the account with its code.
    const node = (tag: number, authority: number) =>
      Bun.serve({
        port: 0,
        async fetch(request) {
          const { params } = (await request.json()) as { params: string[] };
          const data = Buffer.alloc(45);
          if (params[0] === "program") data.fill(7, 4, 36);
          else {
            data[12] = tag;
            data.fill(authority, 13, 45);
          }
          const value = {
            owner: upgradeable,
            executable: true,
            data: [data.toString("base64"), "base64"],
          };
          return Response.json({ result: { value } });
        },
      });
    // Nobody, the key of zeros, somebody.
    for (const [tag, authority, expected] of [
      [0, 0, "accepted"],
      [1, 0, "accepted"],
      [1, 7, "make it final"],
    ] as const) {
      const server = node(tag, authority);
      const answer = await checkProgram(server.url.href, "program").then(
        () => "accepted",
        (error: Error) => error.message,
      );
      expect(answer).toContain(expected);
      await server.stop(true);
    }
  });

  test("names the account of a key", () => {
    // RFC 8032, test 1.
    const key =
      "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    expect(solana.account(key)).toBe(
      base58.encode(
        Buffer.from(
          "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
          "hex",
        ),
      ),
    );
  });
});
