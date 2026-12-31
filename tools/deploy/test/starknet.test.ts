import { describe, expect, test } from "bun:test";

import { constructorCalldata, starknet } from "../src/vaults/starknet.ts";

const word = (byte: number) => Buffer.alloc(32, byte);

describe("starknet", () => {
  test("the account follows from the key", () => {
    expect(starknet.account("1234".padStart(64, "0"))).toBe(
      "0x034057df49bad9d59c98523c4abcf03ea95a17280022ab44259c5a5978fdaff5",
    );
  });

  test("the constructor takes the settings as Cairo reads them", () => {
    const rules = {
      stellar: Buffer.concat([Buffer.alloc(16, 1), Buffer.alloc(16, 2)]),
      gateway: word(3),
      operators: [Buffer.alloc(20, 4)],
      operatorQuorum: 1,
      cosigners: [Buffer.alloc(20, 5)],
      cosignerQuorum: 1,
      minimum: 10n,
      maximum: 20n,
      burst: 30n,
      perDay: 40n,
    };
    const [, depositClass, low, high, , , ...rest] = constructorCalldata(
      rules,
      "0x99",
    );
    expect(depositClass).toBe("0x99");
    // A u256 goes in as its low half and then its high half.
    expect([low, high]).toEqual(
      [BigInt(`0x${"02".repeat(16)}`), BigInt(`0x${"01".repeat(16)}`)].map(
        (half) => `0x${half.toString(16)}`,
      ),
    );
    expect(rest.map(Number).slice(0, 4)).toEqual([10, 20, 30, 40]);
    expect(rest.length).toBe(10);
  });
});
