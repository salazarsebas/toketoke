import { afterEach, describe, expect, mock, test } from "bun:test";

import { Keypair, nativeToScVal } from "@stellar/stellar-sdk";

import { inUnits, proposed, setFees } from "../src/fees.ts";
import type { Chain } from "../src/stellar.ts";

afterEach(() => mock.restore());

describe("the smallest fees", () => {
  test("a proposal leaves room for the price and is never below it", () => {
    // A first sweep of 210,545 gas at a price of 1.002 gwei, in units of 10^-7 ether.
    const cost = inUnits(210_545n * 1_002_000_000n, 18);
    expect(cost).toBe(2_110n);
    expect(proposed(cost, 3n)).toBe(6_400n);
    expect(proposed(7n, 3n)).toBe(21n);
    expect(inUnits(1n, 9)).toBe(1n);
  });

  const amounts = (min_in: bigint, min_out: bigint) => ({ min_in, min_out });

  function gateway(next: { min_in: bigint; min_out: bigint }) {
    const send = mock((..._: unknown[]) => Promise.resolve("hash"));
    const read = () =>
      Promise.resolve(
        nativeToScVal(
          { current: amounts(1n, 2n), next, from: 0n },
          {
            type: {
              current: ["symbol", "i128"],
              next: ["symbol", "i128"],
              from: ["symbol", "u64"],
            },
          },
        ),
      );
    const council = {
      account: Keypair.random().publicKey(),
      signers: [Keypair.random()],
    };
    const contract = "CAXX5DNUAOICOYVQU4ZYSARN5YYXFPKW7PLP5CDNFL6WMT3764QJ54U7";
    const run = (min_in: bigint, min_out: bigint) =>
      setFees(
        { send, read } as unknown as Chain,
        contract,
        council,
        min_in,
        min_out,
      );
    return { run, send, council };
  }

  test("sends nothing that is set or announced already", async () => {
    const { run, send } = gateway(amounts(30n, 40n));
    expect(await run(30n, 40n)).toBe("unchanged");
    expect(send).not.toHaveBeenCalled();
  });

  test("the council sends a change, as the source of the transaction", async () => {
    const { run, send, council } = gateway(amounts(1n, 2n));
    expect(await run(30n, 40n)).toBe("sent");
    expect(send.mock.calls[0]!.slice(2)).toEqual([
      council.signers,
      undefined,
      council.account,
    ]);
  });
});
