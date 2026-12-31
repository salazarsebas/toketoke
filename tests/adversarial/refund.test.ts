/**
 * The depositor takes a deposit that was never credited back alone, with the
 * refund key, after 4,320 blocks. No server and no guardian takes part. It
 * mines thousands of blocks, so it runs last.
 */
import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { join } from "node:path";

import { secp256k1 } from "@noble/curves/secp256k1.js";
import { ripemd160 } from "@noble/hashes/legacy.js";
import { Keypair, scValToNative } from "@stellar/stellar-sdk";

import { takeBack } from "../../examples/take-back.ts";
import { load } from "../../tools/deploy/src/wasm.ts";
import { chain } from "../e2e/lib/fixture.ts";
import { DATA, regtest } from "../e2e/lib/regtest.ts";
import { deployLab } from "../e2e/lib/stack.ts";

const REFUND_AFTER = 4320;
const SATS = 1_000_000n;
const FEE = 1_000n;

const sha256 = (b: Uint8Array) => createHash("sha256").update(b).digest();
test("the refund branch opens after 4,320 blocks and not one earlier", async () => {
  const bitcoin = await regtest();
  const keep = await Bun.file(join(DATA, "lab.json")).exists();
  const deployment = await deployLab(bitcoin.url, !keep);

  const key = Buffer.from(secp256k1.utils.randomSecretKey());
  const publicKey = Buffer.from(secp256k1.getPublicKey(key, true));
  const wasm = load(process.env.E2E_WASM_DIR!);
  const terms = {
    version: 0,
    to: Keypair.random().publicKey(),
    salt: 1,
    refund: Buffer.from(ripemd160(sha256(publicKey))),
  };
  const [script, scriptPubKey] = scValToNative(
    await chain.read(
      deployment.contracts.bridge,
      "deposit_address",
      ...wasm.bridge.args("deposit_address", { terms }),
    ),
  ) as [Uint8Array, Uint8Array];

  const described = await bitcoin.node.call<{ segwit: { address: string } }>(
    "decodescript",
    [Buffer.from(script).toString("hex")],
  );
  const address = described.segwit.address;
  const txid = await bitcoin.wallet<string>("sendtoaddress", [
    address,
    Number(SATS) / 1e8,
  ]);
  const sent = await bitcoin.node.call<{
    vout: { n: number; scriptPubKey: { hex: string } }[];
  }>("getrawtransaction", [txid, true]);
  const own = Buffer.from(scriptPubKey).toString("hex");
  const vout = sent.vout.find((o) => o.scriptPubKey.hex === own)!.n;

  const to = await bitcoin.wallet<string>("getnewaddress", ["", "bech32"]);
  // The script people are given, not a copy of it.
  const refund = takeBack({
    witnessScript: Buffer.from(script).toString("hex"),
    secret: key,
    coin: { txid, vout, sats: SATS },
    to,
    fee: FEE,
    network: "regtest",
  });

  const accepted = async () => {
    const [result] = await bitcoin.node.call<
      { allowed: boolean; "reject-reason"?: string }[]
    >("testmempoolaccept", [[refund]]);
    return result!;
  };
  await bitcoin.mine(REFUND_AFTER - 1);
  expect((await accepted())["reject-reason"]).toBe("non-BIP68-final");
  await bitcoin.mine(1);
  expect((await accepted()).allowed).toBe(true);
  await bitcoin.node.call("sendrawtransaction", [refund]);
  await bitcoin.mine(1);
  const back = await bitcoin.wallet<number>("getreceivedbyaddress", [to, 1]);
  expect(BigInt(Math.round(back * 1e8))).toBe(SATS - FEE);
  await bitcoin.stop();
}, 900_000);
