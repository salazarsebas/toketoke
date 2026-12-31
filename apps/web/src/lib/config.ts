// Fixed when the site is built, from the deployment file. The server cannot change any of it.
declare const __SETTINGS__: {
  bitcoinNetwork: "signet" | "regtest";
  bridge: string;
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
