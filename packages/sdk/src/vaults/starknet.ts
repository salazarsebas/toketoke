import { keccak_256 } from "@noble/hashes/sha3.js";
import { computeHashOnElements } from "@scure/starknet";

import { fromHex, toHex, utf8 } from "../bytes.ts";
import type { PinnedRoute, RefundCall } from "../vaults.ts";

/** Contract addresses are below this. */
const ADDRESSES = 2n ** 251n - 256n;
/** What a `ContractAddress` of Cairo holds. A coin cannot be sent to anything larger. */
const LIMIT = 2n ** 251n;

const toWord = (felt: bigint) => fromHex(felt.toString(16).padStart(64, "0"));
const number = (bytes: Uint8Array) => BigInt(`0x0${toHex(bytes)}`);

/** The case of each letter is a checksum over the address without its leading zeros. */
function checksum(address: Uint8Array): string {
  const first = address.findIndex((byte) => byte !== 0);
  const hash = toHex(keccak_256(address.subarray(first < 0 ? 31 : first)));
  return [...toHex(address)]
    .map((c, i) => (hash[i]! >= "8" ? c.toUpperCase() : c))
    .join("");
}

export function parse(text: string): Uint8Array | null {
  if (!/^0x[0-9a-fA-F]{1,64}$/.test(text)) return null;
  const felt = BigInt(text);
  if (felt >= LIMIT) return null;
  const address = toWord(felt);
  const digits = text.slice(2);
  // One case throughout carries no checksum.
  const plain =
    digits === digits.toLowerCase() || digits === digits.toUpperCase();
  return plain || checksum(address).endsWith(digits) ? address : null;
}

export function show(address: Uint8Array): string {
  return `0x${toHex(address)}`;
}

/** What `deploy_syscall` of the vault gives, with salt 0 and `[coin, commit]`. */
export function depositAddress(
  route: PinnedRoute,
  commit: Uint8Array,
): Uint8Array {
  const classHash = route.derivation["class_hash"];
  if (!classHash) throw new TypeError("the route names no class hash");
  const calldata = [
    number(fromHex(route.coin)),
    number(commit.subarray(0, 16)),
    number(commit.subarray(16)),
  ];
  const hash = computeHashOnElements([
    number(utf8("STARKNET_CONTRACT_ADDRESS")),
    number(fromHex(route.vault)),
    0n,
    BigInt(classHash),
    BigInt(computeHashOnElements(calldata) as string),
  ]);
  return toWord(BigInt(hash as string) % ADDRESSES);
}

/** A `u256` goes as its low half and then its high half. */
export function refund(
  route: PinnedRoute,
  inner: Uint8Array,
  to: Uint8Array,
): RefundCall {
  const halves = (word: Uint8Array) =>
    [word.subarray(16), word.subarray(0, 16)].map(
      (half) => `0x${number(half).toString(16)}`,
    );
  return {
    contractAddress: show(fromHex(route.vault)),
    entrypoint: "refund",
    calldata: [...halves(inner), ...halves(to)],
  };
}
