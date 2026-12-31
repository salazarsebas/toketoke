/** What a search text is, so that the right question is asked. */
import { isAddressOn, isTxOn, NETWORKS } from "./networks.ts";

export function kind(text: string): "id" | "hash" | "address" | null {
  const v = text.trim();
  if (/^tr_[0-9a-z]{16,40}$/.test(v)) return "id";
  if (/^[0-9a-fA-F]{64}$/.test(v)) return "hash";
  if (/^([GC][A-Z2-7]{55}|(tb1|bcrt1)[0-9a-z]{20,90})$/i.test(v))
    return "address";
  const others = NETWORKS.flatMap((n) => n.route ?? []);
  // Starknet's addresses and hashes look alike, and a transfer is searched by address.
  if (others.some((r) => isAddressOn(r, v))) return "address";
  return others.some((r) => isTxOn(r, v)) ? "hash" : null;
}
