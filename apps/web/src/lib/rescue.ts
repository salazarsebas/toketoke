// A Bitcoin key made in this browser, for people who have no Bitcoin wallet. It
// is the way back of a deposit, so only the person who saves it can use it.
import { secp256k1 } from "@noble/curves/secp256k1";
import { ripemd160 } from "@noble/hashes/legacy";
import { sha256 } from "@noble/hashes/sha2";
import { segwitAddress } from "toketoke";

import { BITCOIN_NAME, NETWORK } from "./network.ts";
import { TOOL } from "./recovery.ts";

const BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
/** Version byte of a private key on the test networks, and the mark for a compressed public key. */
const TESTNET_KEY = 0xef;
const COMPRESSED = 0x01;

function base58check(payload: Uint8Array): string {
  const all = [...payload, ...sha256(sha256(payload)).slice(0, 4)];
  let value = all.reduce((sum, byte) => sum * 256n + BigInt(byte), 0n);
  let out = "";
  for (; value > 0n; value /= 58n) out = BASE58[Number(value % 58n)] + out;
  return "1".repeat(all.findIndex((byte) => byte !== 0)) + out;
}

export function rescueKey(
  secret: Uint8Array = secp256k1.utils.randomPrivateKey(),
): {
  address: string;
  wif: string;
} {
  const address = segwitAddress(
    0,
    ripemd160(sha256(secp256k1.getPublicKey(secret, true))),
    NETWORK,
  );
  return {
    address,
    wif: base58check(Uint8Array.of(TESTNET_KEY, ...secret, COMPRESSED)),
  };
}

export const rescueFile = (
  { address, wif }: { address: string; wif: string },
  refundAfter: number,
): string =>
  [
    `toketoke rescue key, ${BITCOIN_NAME} (test coins with no value)`,
    "",
    `Address:     ${address}`,
    `Private key: ${wif}`,
    "",
    "Keep this file private. Whoever has the private key can take the coins.",
    `If a deposit is never credited, this key can take it back after ${refundAfter.toLocaleString("en-US")} Bitcoin`,
    "blocks. You will also need the recovery details of that transfer, which the transfer",
    "page lets you download. Then use the take-back tool with both files:",
    TOOL,
    "",
  ].join("\n");
