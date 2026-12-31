// Where a link may lead. Addresses of transactions are built here from chain and hash, so
// that nothing the server says decides where "Open transaction" goes.
import { chains } from "toketoke";

import { BITCOIN, LAB } from "./network.ts";

const HOSTS = new Set([
  "stellar.expert",
  "mempool.space",
  "www.freighter.app",
  "github.com",
]);

/** An internal path, or https to one of the hosts above. */
export function allowed(href: string): boolean {
  if (href.includes("\\")) return false;
  if (href.startsWith("/")) return !href.startsWith("//");
  try {
    const url = new URL(href);
    return (
      url.protocol === "https:" &&
      !url.username &&
      HOSTS.has(url.host) &&
      href.startsWith("https://")
    );
  } catch {
    return false;
  }
}

export const isHash = (hash: unknown): hash is string =>
  typeof hash === "string" && /^[0-9a-f]{64}$/.test(hash);

export function txUrl(chain: string, hash: string): string | null {
  if (!isHash(hash)) return null;
  if (chain === chains.stellarTestnet)
    return `https://stellar.expert/explorer/testnet/tx/${hash}`;
  // The lab's chain has no explorer.
  return chain === BITCOIN && !LAB
    ? `https://mempool.space/signet/tx/${hash}`
    : null;
}

/** A transaction link the server sent, built again from what it names. */
export function signedUrl(url: string | null): string | null {
  const found =
    /^https:\/\/[\w.]+\/(?:explorer\/testnet|signet)\/tx\/(\w+)$/.exec(
      url ?? "",
    );
  if (!found) return null;
  const chain = url!.startsWith("https://stellar.expert/")
    ? chains.stellarTestnet
    : BITCOIN;
  return txUrl(chain, found[1]!);
}
