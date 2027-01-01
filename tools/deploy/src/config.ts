/** What differs between the two environments, and every number of a deployment. */

export interface Environment {
  name: "lab" | "testnet";
  /** Constructor arguments of the light client. */
  light: { pow_limit_bits: number; retarget: boolean; challenge: string };
  /** Genesis block hash in the byte order of a header. */
  genesis: string;
  /** Blocks between the tip and the checkpoint. */
  checkpointDepth: number;
  esplora: string[];
  /** Vaults on other networks, those whose node is named. */
  routes: RouteSettings[];
}

export type Kind = "ethereum" | "solana" | "starknet";

/** A vault on another network and the token that stands for its coin. */
export interface RouteSettings {
  asset: "eth" | "sol" | "strk";
  kind: Kind;
  name: string;
  symbol: string;
  decimals: number;
  chainName: string;
  explorer: string | null;
  /** The highest address that exists there. */
  lastAddress: bigint;
  rules: RouteRules;
  times: typeof VAULT_TIMES;
  rpc: string;
}

/** Settings of a vault and its gateway, in units of the token. */
export interface RouteRules {
  /** Smallest deposit and smallest withdrawal. */
  minimum: bigint;
  maximum: bigint;
  burst: bigint;
  per_day: bigint;
  /**
   * The smallest fees at the start, for a deposit and for a withdrawal: what a sweep and a
   * release cost, with room for a price of gas that multiplies. `cli.ts fees` measures it,
   * and the council changes them with `cli.ts set-fees`.
   */
  fee_min_in: bigint;
  fee_min_out: bigint;
  /** No smallest fee can ever be set above this. Below `minimum`, so that a fee never eats a deposit. */
  fee_ceiling: bigint;
  fee_ppm: bigint;
}

/** Seconds. A higher smallest fee is announced this long before it is charged. */
export const FEE_DELAY = 86_400n;

/**
 * Seconds without a sign of the guardians before the recovery holders of a vault may name
 * others, and seconds until those can take over.
 */
export const VAULT_TIMES = { quiet: 182n * 86_400n, delay: 14n * 86_400n };

/** Only a lab can shorten the waits, for a test that has to live through them. */
function vaultTimes(environment: "lab" | "testnet", symbol: string) {
  const set = process.env[`${symbol}_VAULT_TIMES`];
  if (environment !== "lab" || !set) return VAULT_TIMES;
  const [quiet, delay] = set.split(",").map(BigInt);
  if (!quiet || !delay) throw new Error(`${symbol}_VAULT_TIMES is quiet,delay`);
  return { quiet, delay };
}

/** One transfer takes at most a quarter of the bucket, so that others before it do not make it wait. */
const rules = (
  minimum: bigint,
  burst: bigint,
  per_day: bigint,
  [fee_min_in, fee_min_out, fee_ceiling]: [bigint, bigint, bigint],
): RouteRules => ({
  minimum,
  maximum: burst / 4n,
  burst,
  per_day,
  fee_min_in,
  fee_min_out,
  fee_ceiling,
  fee_ppm: 1000n,
});

export const NETWORKS = [
  {
    asset: "eth",
    kind: "ethereum",
    name: "Ether",
    symbol: "ETH",
    decimals: 18,
    testnet: ["Ethereum Sepolia", "https://sepolia.etherscan.io"],
    local: "Local Ethereum",
    lastAddress: 2n ** 160n - 1n,
    rules: rules(50_000n, 10_000_000n, 100_000_000n, [640n, 1_200n, 40_000n]),
  },
  {
    asset: "sol",
    kind: "solana",
    name: "Solana",
    symbol: "SOL",
    decimals: 9,
    testnet: ["Solana devnet", "https://explorer.solana.com"],
    local: "Local Solana",
    lastAddress: 2n ** 256n - 1n,
    rules: rules(100_000n, 500_000_000n, 5_000_000_000n, [
      16_000n,
      11_000n,
      90_000n,
    ]),
  },
  {
    asset: "strk",
    kind: "starknet",
    name: "Starknet Token",
    symbol: "STRK",
    decimals: 18,
    testnet: ["Starknet Sepolia", "https://sepolia.voyager.online"],
    local: "Local Starknet",
    // Addresses are below 2^251 - 256, which is less than the field has.
    lastAddress: 2n ** 251n - 257n,
    rules: rules(250_000_000n, 1_000_000_000_000n, 10_000_000_000_000n, [
      62_000_000n,
      62_000_000n,
      200_000_000n,
    ]),
  },
] as const;

/**
 * What no contract can check by itself, because the numbers sit in a vault, a gateway and
 * an issuer: with others, coins or tokens could get stuck.
 */
export function checkRules(rules: RouteRules, lastAddress: bigint): void {
  const { minimum, maximum, burst, per_day, fee_ceiling, fee_ppm } = rules;
  const fees = [rules.fee_min_in, rules.fee_min_out];
  const holds =
    fees.every((fee) => fee > 0n && fee <= fee_ceiling) &&
    // The gateway refuses a ceiling that reaches the smallest deposit.
    minimum > fee_ceiling &&
    fee_ppm >= 0n &&
    fee_ppm < 1_000_000n &&
    // A vault splits what is above the maximum, and no part may be below the minimum.
    maximum >= 2n * minimum &&
    maximum <= burst &&
    per_day > 0n &&
    burst < 2n ** 63n &&
    per_day < 2n ** 63n &&
    lastAddress < 2n ** 256n;
  if (!holds) throw new Error("the rules of a route do not fit together");
}

/** A network is deployed to if `<SYMBOL>_RPC_URL` names a node of it. */
const routes = (environment: "lab" | "testnet"): RouteSettings[] =>
  NETWORKS.flatMap(({ testnet, local, ...network }) => {
    const rpc = process.env[`${network.symbol}_RPC_URL`];
    if (!rpc) return [];
    const [chainName, explorer] =
      environment === "lab" ? [local, null] : testnet;
    const times = vaultTimes(environment, network.symbol);
    return [{ ...network, chainName, explorer, rpc, times }];
  });

const reversed = (hex: string) =>
  Buffer.from(hex, "hex").reverse().toString("hex");

/** Challenge of the default public signet: a bare 1-of-2 multisig. */
const SIGNET_CHALLENGE =
  "512103ad5e0edad18cb1f0fc0d28a3d4f1f3e445640337489abb10404f2d1e086be430210359ef5021964fe22d6f8e05b2463c9540ce96883fe3b278760f048f5189f2e6c452ae";

export const ENVIRONMENTS: Record<Environment["name"], Environment> = {
  lab: {
    name: "lab",
    light: { pow_limit_bits: 0x207fffff, retarget: false, challenge: "" },
    genesis: reversed(
      "0f9188f13cb7b2c71f2a335e3a4fc328bf5beb436012afca590b1a11466e2206",
    ),
    checkpointDepth: 0,
    esplora: [],
    routes: routes("lab"),
  },
  testnet: {
    name: "testnet",
    light: {
      pow_limit_bits: 0x1e0377ae,
      retarget: true,
      challenge: SIGNET_CHALLENGE,
    },
    genesis: reversed(
      "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6",
    ),
    checkpointDepth: 6,
    esplora: [
      "https://mempool.space/signet/api",
      "https://blockstream.info/signet/api",
    ],
    routes: routes("testnet"),
  },
};

export const ASSET_CODE = "tkBTC";

/** How many keys a group has and how many of them have to sign. Each vault of a route has its own recovery keys. */
export const GROUPS = {
  operators: { size: 7, threshold: 5 },
  cosigners: { size: 3, threshold: 2 },
  recovery: { size: 3, threshold: 2 },
};

const HOUR = 3600;
const DAY = 24 * HOUR;
const BTC_SATS = 100_000_000n;
/** The asset has seven decimals, so one of its units is ten satoshis. */
const SATS_PER_UNIT = 10n;
const units = (sats: bigint) => sats / SATS_PER_UNIT;

export const BRIDGE_RULES = {
  min_confirmations: 3,
  final_confirmations: 3,
  fresh: 1008,
  refund_after: 4320,
  recover_after: 26_280,
  max_lag: 4 * HOUR,
  min_amount: 5000n,
  min_coin: 5000n,
  fee_ppm: 1000n,
  fee_min: units(500n),
  window_sats: 3n * BTC_SATS,
  window: 10_368n,
  large_sats: BTC_SATS,
  large_delay: BigInt(6 * HOUR),
  patience: BigInt(2 * HOUR),
  stop_length: BigInt(DAY),
  stop_pause: BigInt(7 * DAY),
};

export const ISSUER_RULES = {
  burst: units(3n * BTC_SATS),
  per_day: units(25n * BTC_SATS),
  ceiling: units(100n * BTC_SATS),
};

export const REGISTRY_RULES = {
  /** An attestation lives at most this long. */
  max_validity: BigInt(DAY),
  /** Notice before the recovery holders replace guardians that are gone. */
  recovery_delay: BigInt(7 * DAY),
};
