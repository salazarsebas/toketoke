// tkBTC is the asset this site was built for. The server's asset list is only compared
// with it, never signed or vouched for.
import type { Asset } from "toketoke";

import { settings } from "./config.ts";

export function pinned() {
  const asset = settings().asset;
  return asset
    ? {
        ...asset,
        decimals: 7,
        reference: `${asset.code}:${asset.issuer}`,
      }
    : null;
}

/** Whether the server names another Stellar asset or token contract than the pinned one. */
export function disagrees(
  assets: Asset[],
  reference: string,
  contract?: string,
): boolean {
  return assets
    .flatMap((a) => a.deployments)
    .some(
      (d) =>
        d.kind === "stellar_asset" &&
        (d.reference !== reference ||
          (!!contract && !!d.contract && d.contract !== contract)),
    );
}

export const DISAGREES =
  "The server names another token than the one this site was built for. Do not trust what it says about tkBTC. Nothing is signed for it.";

/** Why a pasted asset is or is not ours. A name alone proves nothing. */
export function judge(
  text: string,
  ours: { code: string; issuer: string; contract: string | null },
): { ok: boolean; text: string } {
  const v = text.trim();
  const [code, id] = /[:-]/.test(v)
    ? v.split(/[:-]/)
    : /^[GC][A-Z2-7]{55}$/.test(v)
      ? ["", v]
      : [v, ""];
  if (!id)
    return {
      ok: false,
      text: `A name proves nothing: anyone can create a token called ${ours.code}. Paste its issuer or its contract.`,
    };
  if (
    (id === ours.issuer || id === ours.contract) &&
    (!code || code === ours.code)
  )
    return {
      ok: true,
      text: `This is toketoke's ${ours.code} on Stellar testnet.`,
    };
  return {
    ok: false,
    text:
      code?.toLowerCase() === ours.code.toLowerCase()
        ? `Same name, different issuer. This is not toketoke's ${ours.code}, and toketoke will not give BTC for it.`
        : "toketoke did not issue this, and will not give BTC for it.",
  };
}
