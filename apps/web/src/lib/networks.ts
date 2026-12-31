// The networks this site was built for. Bitcoin is always there, the others come from
// `routes` of the deployment file. What the SDK does not know about them yet is here.
import { type Amount, chains } from "toketoke";

import type { RouteSettings } from "./config.ts";
import { fixed } from "./format.ts";
import { BITCOIN, BITCOIN_NAME, LAB } from "./network.ts";

declare const __SETTINGS__: {
  routes: RouteSettings[];
  asset: { code: string; issuer: string; contract: string } | null;
};
const built =
  typeof __SETTINGS__ === "undefined"
    ? { routes: [], asset: null }
    : __SETTINGS__;

export type AssetId = "btc" | "eth" | "sol" | "strk";

export interface Net {
  id: AssetId;
  symbol: string;
  name: string;
  /** The token on Stellar. */
  token: string;
  chain: string;
  chainName: string;
  decimals: number;
  issuer: string | null;
  contract: string | null;
  /** Null for Bitcoin. */
  route: RouteSettings | null;
}

export const NETWORKS: Net[] = [
  {
    id: "btc",
    symbol: "BTC",
    name: "Bitcoin",
    token: built.asset?.code ?? "tkBTC",
    chain: BITCOIN,
    chainName: BITCOIN_NAME,
    decimals: 8,
    issuer: built.asset?.issuer ?? null,
    contract: built.asset?.contract ?? null,
    route: null,
  },
  ...built.routes.map((r): Net => {
    const [token = "", issuer = null] = r.token_asset.split(":");
    return {
      id: r.asset,
      symbol: r.symbol,
      name: r.name,
      token,
      chain: r.chain,
      chainName: r.chain_name,
      decimals: r.decimals,
      issuer,
      contract: r.contracts.token,
      route: r,
    };
  }),
];

export const net = (id: string): Net | undefined =>
  NETWORKS.find((n) => n.id === id);
export const netOn = (chain: string): Net | undefined =>
  NETWORKS.find((n) => n.chain === chain);

export const chainName = (chain: string): string =>
  chain === chains.stellarTestnet
    ? "Stellar testnet"
    : (netOn(chain)?.chainName ?? "unknown chain");

/**
 * A coin of 18 decimals without the zeros beyond the seventh, which is as far as the
 * token on Stellar counts. No other digit is dropped.
 */
export function coins(amount: Amount): string {
  const text = fixed(amount);
  return amount.decimals > 8 ? text.replace(/(\.\d{7}\d*?)0+$/, "$1") : text;
}

/** Units of a token on Stellar, from the text of a deployment file. */
export const tokens = (units: string): string =>
  fixed({ units: BigInt(units), decimals: 7 });

const BASE58 = "[1-9A-HJ-NP-Za-km-z]";
const SHAPES = {
  ethereum: {
    address: /^0x[0-9a-fA-F]{40}$/,
    tx: /^0x[0-9a-f]{64}$/,
  },
  starknet: {
    address: /^0x[0-9a-fA-F]{1,64}$/,
    tx: /^0x[0-9a-f]{1,64}$/,
  },
  solana: {
    address: new RegExp(`^${BASE58}{32,44}$`),
    tx: new RegExp(`^${BASE58}{64,88}$`),
  },
};

export const isAddressOn = (route: RouteSettings, text: string): boolean =>
  SHAPES[route.kind].address.test(text);
export const isTxOn = (route: RouteSettings, hash: string): boolean =>
  SHAPES[route.kind].tx.test(hash);

/** A page of the network's explorer. Built from the pinned settings alone. */
export function explorerUrl(
  n: Net,
  what: "tx" | "address",
  id: string,
): string | null {
  if (!n.route)
    return LAB ? null : `https://mempool.space/signet/${what}/${id}`;
  const { explorer, kind } = n.route;
  const ok = what === "tx" ? isTxOn(n.route, id) : isAddressOn(n.route, id);
  if (!explorer || !ok) return null;
  const path = what === "address" && kind === "starknet" ? "contract" : what;
  return `${explorer}/${path}/${id}${kind === "solana" ? "?cluster=devnet" : ""}`;
}
