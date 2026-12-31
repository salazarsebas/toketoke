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
}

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
  },
};

export const ASSET_CODE = "tkBTC";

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
