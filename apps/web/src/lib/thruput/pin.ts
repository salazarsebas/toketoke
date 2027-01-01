// What the pages about Thruput sign and vouch for, taken from the deployment file when the
// site is built. A deployment without it has no such page.

export interface ThruputSettings {
  /** Hash of the Thruput network, and our token there, both in hex. */
  network: string;
  bridge: string;
  /** As Thruput writes addresses, like `client`. */
  bridgeAddress: string;
  client: string;
  escrow: string;
  token: string;
  operators: string;
  cosigners: string;
  rpc: string;
  explorer: string | null;
  /** Of Stellar's validators, how many of those the contract on Thruput knows have to have signed. */
  quorum: number;
  validators: number;
  /** What a burn takes of Thruput's own coin for its storage, in its smallest units. */
  storage: string | null;
  /** Units with 7 decimals, as text, except `feePpm`. */
  rules: Record<
    "minimum" | "maximum" | "feePpm" | "feeMinIn" | "feeMinOut" | "feeCeiling",
    string
  >;
}

const EXPLORERS: Record<string, string> = {
  "https://rpc.thruput.network": "https://explorer.thruput.network",
};

/** Null without the part. A part that misses something stops the build. */
export function pin(part: unknown): ThruputSettings | null {
  if (!part) return null;
  const at = (path: string): unknown =>
    path
      .split(".")
      .reduce<unknown>((v, key) => (v as Record<string, unknown>)?.[key], part);
  const read = (path: string, shape: RegExp): string => {
    const value = at(path);
    if (typeof value !== "string" || !shape.test(value))
      throw new Error(`deployment: thruput.${path} is missing or unusable`);
    return value;
  };
  const word = /^[0-9a-f]{64}$/;
  const contract = /^C[A-Z2-7]{55}$/;
  const base58 = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/;
  const units = /^[1-9]\d{0,18}$/;
  const rpc = read("rpc", /^(https?:\/\/[^\s"']+|\/[\w-]+)$/);
  const validators = at("stellar.validators");
  const quorum = at("stellar.quorum");
  if (!Array.isArray(validators) || typeof quorum !== "number" || quorum < 1)
    throw new Error("deployment: thruput.stellar is missing or unusable");
  return {
    network: read("network", word),
    bridge: read("bridge", word),
    bridgeAddress: read("bridge_address", base58),
    client: read("client_address", base58),
    escrow: read("contracts.escrow", contract),
    token: read("contracts.token", contract),
    operators: read("contracts.operators", contract),
    cosigners: read("contracts.cosigners", contract),
    rpc,
    explorer: EXPLORERS[rpc] ?? null,
    quorum,
    validators: validators.length,
    // The deployment does not name this yet: the one place to change when it does.
    storage:
      at("burn_storage") === undefined ? null : read("burn_storage", units),
    rules: {
      minimum: read("rules.minimum", units),
      maximum: read("rules.maximum", units),
      feePpm: read("rules.fee_ppm", units),
      feeMinIn: read("rules.fee_min_in", units),
      feeMinOut: read("rules.fee_min_out", units),
      feeCeiling: read("rules.fee_ceiling", units),
    },
  };
}
