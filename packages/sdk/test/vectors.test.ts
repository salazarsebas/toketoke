// The vectors hold what the contracts computed, so this package derives the same.
import { describe, expect, test } from "bun:test";

import regtest from "../../../crates/bitcoin/vectors/regtest.json" with { type: "json" };
import signet from "../../../crates/bitcoin/vectors/signet.json" with { type: "json" };
import vault from "../../../crates/chains/vectors/vault.json" with { type: "json" };
import { fromHex, toHex } from "../src/bytes.ts";
import {
  type BitcoinNetwork,
  chains,
  depositAddress,
  outputScript,
  segwitAddress,
  vaultCommit,
} from "../src/index.ts";
import { encodeAddress } from "../src/strkey.ts";
import { network } from "../src/vaults.ts";

/** How many of each group have to sign. The vectors list the keys only. */
const THRESHOLDS = { operators: 5, cosigners: 2 };

for (const vectors of [signet, regtest]) {
  const network = vectors.network as BitcoinNetwork;
  const other: BitcoinNetwork = network === "signet" ? "regtest" : "signet";
  const vault = {
    operators: { threshold: THRESHOLDS.operators, keys: vectors.operators },
    cosigners: { threshold: THRESHOLDS.cosigners, keys: vectors.cosigners },
    refundAfter: Number(vectors.refund_after),
  };

  describe(network, () => {
    for (const vector of vectors.deposits) {
      test(`deposit ${vector.name}`, async () => {
        const refundAddress = segwitAddress(
          0,
          fromHex(vector.terms.refund),
          network,
        );
        const terms = {
          bridge: vectors.bridge,
          recipient: vector.terms.to,
          refundAddress,
          salt: Number(vector.terms.salt),
          bitcoinNetwork: network,
        };
        expect(await depositAddress(terms, vault)).toEqual({
          address: vector.address,
          witnessScript: vector.witness_script,
        });
        expect(toHex(outputScript(vector.address, network))).toBe(
          vector.script_pubkey,
        );
        expect(() => outputScript(vector.address, other)).toThrow(TypeError);
        const mixed = depositAddress(
          { ...terms, bitcoinNetwork: other },
          vault,
        );
        expect(await mixed.catch((e: unknown) => e)).toBeInstanceOf(TypeError);
      });
    }

    test("payout scripts of every form", () => {
      // The bech32 ones. The other outputs are older forms, and an anchor that only
      // adds a fee.
      const scripts = vectors.payouts
        .flatMap((payout) =>
          payout.outputs.map((output) => output.script_pubkey),
        )
        .filter((script) => /^(00|5120)/.test(script));
      const forms = new Set<string>();
      for (const script of scripts) {
        const bytes = fromHex(script);
        const version = bytes[0] ? bytes[0] - 0x50 : 0;
        const address = segwitAddress(version, bytes.slice(2), network);
        expect(toHex(outputScript(address, network))).toBe(script);
        forms.add(`${version}:${bytes.length - 2}`);
      }
      expect([...forms].sort()).toEqual(["0:20", "0:32", "1:32"]);
    });
  });
}

// What the gateway, the vaults and the guardians compute, for a deposit with and without memo.
describe("commits of the vaults", () => {
  const CHAINS: Record<string, string> = {
    ethereum: chains.ethereumSepolia,
    solana: chains.solanaDevnet,
    starknet: chains.starknetSepolia,
  };
  // Of Stellar testnet, which is what `vaultCommit` takes by default.
  const TESTNET =
    "cee0302d59844d32bdca915c8203dd44b33fbb7edc19051ea37abedf28ecd472";

  for (const route of vault.cases) {
    for (const deposit of route.deposits) {
      test(`${route.name}, memo ${deposit.memo ?? "none"}`, async () => {
        expect(route.stellar_network).toBe(TESTNET);
        const chain = CHAINS[route.name]!;
        const { show } = await network(chain);
        const kind = deposit.to_kind === "account" ? "G" : "C";
        expect(
          await vaultCommit({
            gateway: encodeAddress("C", fromHex(route.gateway)),
            recipient: encodeAddress(kind, fromHex(deposit.to)),
            ...(deposit.memo !== null && { memo: deposit.memo }),
            salt: deposit.salt,
            chain,
            refundAddress: show(fromHex(deposit.refund)),
          }),
        ).toEqual({
          inner: deposit.inner,
          refund: deposit.refund,
          commit: deposit.commit,
          memo: deposit.memo,
        });
      });
    }
  }
});
