// The tokens this site was built for. The server's asset list is only compared with them,
// never signed or vouched for.
import type { Asset } from "toketoke";

import { type AssetId, net } from "./networks.ts";

export function pinned(asset: AssetId = "btc") {
  const n = net(asset);
  return n?.issuer && n.contract
    ? {
        code: n.token,
        issuer: n.issuer,
        contract: n.contract,
        decimals: 7,
        reference: `${n.token}:${n.issuer}`,
      }
    : null;
}

/** Whether the server names another Stellar asset or token contract than the pinned one. */
export function disagrees(
  assets: Asset[],
  reference: string,
  contract?: string,
  asset: AssetId = "btc",
): boolean {
  return assets
    .filter((a) => a.id === asset)
    .flatMap((a) => a.deployments)
    .some(
      (d) =>
        d.kind === "stellar_asset" &&
        (d.reference !== reference ||
          (!!contract && !!d.contract && d.contract !== contract)),
    );
}

export const disagreesText = (token: string) =>
  `The server names another token than the one this site was built for. Do not trust what it says about ${token}. Nothing is signed for it.`;
export const DISAGREES = disagreesText("tkBTC");

/** Why a pasted asset is or is not one of ours. A name alone proves nothing. */
export function judge(
  text: string,
  ...ours: { code: string; issuer: string; contract: string | null }[]
): { ok: boolean; text: string } {
  const v = text.trim();
  const [code, id] = /[:-]/.test(v)
    ? v.split(/[:-]/)
    : /^[GC][A-Z2-7]{55}$/.test(v)
      ? ["", v]
      : [v, ""];
  const named = ours.find((t) => t.code.toLowerCase() === code?.toLowerCase());
  if (!id)
    return {
      ok: false,
      text: `A name proves nothing: anyone can create a token called ${named?.code ?? ours[0]?.code}. Paste its issuer or its contract.`,
    };
  // One account may issue several of them: the code then says which.
  const found = ours.find(
    (t) => (id === t.issuer || id === t.contract) && (!code || code === t.code),
  );
  if (found)
    return {
      ok: true,
      text: `This is toketoke's ${found.code} on Stellar testnet.`,
    };
  return {
    ok: false,
    text: named
      ? `Same name, different issuer. This is not toketoke's ${named.code}, and toketoke will not give ${named.code.slice(2)} for it.`
      : "toketoke did not issue this, and will not give a coin for it.",
  };
}
