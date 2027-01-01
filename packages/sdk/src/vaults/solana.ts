import { ed25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { base58 } from "@scure/base";

import { concat, fromHex, toBase64, utf8 } from "../bytes.ts";
import type { PinnedRoute, RefundCall } from "../vaults.ts";

export function parse(text: string): Uint8Array | null {
  // 32 bytes take at most 44 letters, and decoding a long text is slow.
  if (text.length > 44) return null;
  try {
    const address = base58.decode(text);
    return address.length === 32 ? address : null;
  } catch {
    return null;
  }
}

export function show(address: Uint8Array): string {
  return base58.encode(address);
}

function onCurve(bytes: Uint8Array): boolean {
  try {
    // As loose as the runtime, which also takes a y that is not reduced.
    ed25519.Point.fromBytes(bytes, true);
    return true;
  } catch {
    return false;
  }
}

/**
 * The program derived address of `["deposit", vault, commit]`: the hash with the highest
 * bump that is no point of the curve, so that no key can sign for it.
 */
export function depositAddress(
  route: PinnedRoute,
  commit: Uint8Array,
): Uint8Array {
  const program = parse(route.derivation["program"] ?? "");
  if (!program) throw new TypeError("the route names no program");
  const seeds = concat(utf8("deposit"), fromHex(route.vault), commit);
  const end = concat(program, utf8("ProgramDerivedAddress"));
  for (let bump = 255; bump >= 0; bump--) {
    const hash = sha256(concat(seeds, Uint8Array.of(bump), end));
    if (!onCurve(hash)) return hash;
  }
  throw new RangeError("no bump gives an address");
}

const SYSTEM = "11111111111111111111111111111111";

/** Instruction 3: the caller, which is the refund address, takes all at the deposit address. */
export function refund(
  route: PinnedRoute,
  inner: Uint8Array,
  to: Uint8Array,
  commit: Uint8Array,
): RefundCall {
  const key = (pubkey: string, isSigner: boolean, isWritable: boolean) => ({
    pubkey,
    isSigner,
    isWritable,
  });
  return {
    programId: route.derivation["program"]!,
    keys: [
      key(show(to), true, true),
      key(show(fromHex(route.vault)), false, false),
      key(show(depositAddress(route, commit)), false, true),
      key(SYSTEM, false, false),
    ],
    data: toBase64(concat(Uint8Array.of(3), inner)),
  };
}
