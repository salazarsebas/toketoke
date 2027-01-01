import type { ThruputSettings } from "./thruput/pin.ts";

/** One network beside Bitcoin, as `routes` of the deployment file lists it. */
export interface RouteSettings {
  asset: "eth" | "sol" | "strk";
  kind: "ethereum" | "solana" | "starknet";
  chain: string;
  chain_name: string;
  name: string;
  symbol: string;
  decimals: number;
  network: string;
  vault: string;
  vault_address: string;
  coin: string;
  start: number;
  explorer: string | null;
  contracts: Record<
    "gateway" | "issuer" | "token" | "operators" | "cosigners",
    string
  >;
  token_asset: string;
  guardians: {
    operators: string[];
    operator_quorum: number;
    cosigners: string[];
    cosigner_quorum: number;
  };
  /** Units of the token on Stellar, 7 decimals, as text. */
  rules: Record<
    | "minimum"
    | "maximum"
    | "burst"
    | "per_day"
    // A deployment from before the fees had directions has `fee_min` for both.
    | "fee_min"
    | "fee_min_in"
    | "fee_min_out"
    | "fee_ceiling"
    | "fee_delay"
    | "fee_ppm"
    | "withdrawal_minimum",
    string
  >;
  derivation: { class_hash?: string; program?: string };
}

// Fixed when the site is built, from the deployment file. The server cannot change any of it.
declare const __SETTINGS__: {
  thruput: ThruputSettings | null;
  bitcoinNetwork: "signet" | "regtest";
  bridge: string;
  routes: RouteSettings[];
  rpc: string;
  horizon: string;
  recoveryKeys: string[];
  contracts: Partial<
    Record<
      "bridge" | "bitcoin_client" | "guardian_registry" | "issuer" | "token",
      string
    >
  >;
  asset: { code: string; issuer: string; contract: string } | null;
  vault: {
    refundAfter: number;
    recoverAfter: number;
    /** Blocks within which a deposit can be credited. */
    fresh: number;
    quorum: number;
    operators: number;
    cosign: number;
    cosigners: number;
    recover: number;
  };
};

const absolute = (url: string) =>
  url ? new URL(url, location.origin).href.replace(/\/$/, "") : url;

export const settings = () => ({
  ...__SETTINGS__,
  rpc: absolute(__SETTINGS__.rpc),
  horizon: absolute(__SETTINGS__.horizon),
});
