import { keccak_256 } from "@noble/hashes/sha3.js";

import { concat, fromHex, toHex, utf8 } from "../bytes.ts";
import type { PinnedRoute, RefundCall } from "../vaults.ts";

/** The 20 bytes of an address, with zeros in front. */
function word(address: Uint8Array): Uint8Array {
  return concat(new Uint8Array(12), address);
}

/** EIP-55: the case of each letter is a checksum. */
export function show(address: Uint8Array): string {
  const hex = toHex(address.subarray(12));
  const hash = toHex(keccak_256(utf8(hex)));
  const mixed = [...hex].map((c, i) => (hash[i]! >= "8" ? c.toUpperCase() : c));
  return `0x${mixed.join("")}`;
}

export function parse(text: string): Uint8Array | null {
  if (!/^0x[0-9a-fA-F]{40}$/.test(text)) return null;
  const digits = text.slice(2);
  const address = word(fromHex(digits.toLowerCase()));
  // One case throughout carries no checksum.
  const plain =
    digits === digits.toLowerCase() || digits === digits.toUpperCase();
  return plain || show(address) === text ? address : null;
}

/**
 * CREATE2 by the vault, with the commit as salt, of a contract that only sends what it
 * holds to the vault and destroys itself: `PUSH20 <vault> SELFDESTRUCT`.
 */
export function depositAddress(
  route: PinnedRoute,
  commit: Uint8Array,
): Uint8Array {
  const vault = fromHex(route.vault).subarray(12);
  const code = concat(Uint8Array.of(0x73), vault, Uint8Array.of(0xff));
  const hash = keccak_256(
    concat(Uint8Array.of(0xff), vault, commit, keccak_256(code)),
  );
  return word(hash.subarray(12));
}

export function refund(
  route: PinnedRoute,
  inner: Uint8Array,
  to: Uint8Array,
): RefundCall {
  const selector = keccak_256(utf8("refund(bytes32,bytes32)")).subarray(0, 4);
  return {
    to: show(fromHex(route.vault)),
    data: `0x${toHex(concat(selector, inner, to))}`,
  };
}
