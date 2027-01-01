/** The numbers of the deployment, and what no contract can check because they sit in two of them. */

const XLM = 10_000_000n;
const DAY = 86_400n;

/** Validators of Stellar's test network that the client believes, all three of the Stellar Development Foundation. */
export const VALIDATORS = [
  "GDKXE2OZMJIPOSLNA6N6F2BVCI3O777I2OOC4BV7VOYUEHYX7RTRYA7Y",
  "GCUCJTIYXSOXKBSNFGNFWW5MUQ54HKRPGJUTQFJ5RQXZXNOLNXYDHRAP",
  "GC2V2EFSXN6SQTWVYA5EPJPBWWIMSD2XQNKUOHGEKB535AQE2I6IXV2Z",
];
export const QUORUM = 2;

/** Units of XLM and of its token, which has as many decimals. */
export const RULES = {
  /** Least and most of one lock and of one burn. */
  minimum: 2n * XLM,
  maximum: 1_000n * XLM,
  /** Most at once in each direction, and how much of that comes back per day. */
  burst: 4_000n * XLM,
  per_day: 40_000n * XLM,
  /** Most that may exist on Thruput. */
  ceiling: 400_000n * XLM,
  /** Smallest fee of a release, which is sent for the user. Of a lock, which the user sends, only the relay's share. */
  fee_min_in: XLM / 10n,
  fee_min_out: XLM / 100n,
  fee_ceiling: XLM,
  fee_ppm: 1000n,
  fee_delay: DAY,
  stop_length: DAY,
  stop_pause: 7n * DAY,
};

/** The settings of both sides that have to fit together. Names of contracts are hex. */
export interface Sides {
  bridge: {
    address: string;
    client: string;
    escrow: string;
    unpayable: string[];
    minimum: bigint;
    maximum: bigint;
    burst: bigint;
  };
  escrow: {
    address: string;
    thruput: string;
    network: string;
    asset: string;
    token: string;
    operators: string;
    cosigners: string;
    minimum: bigint;
    maximum: bigint;
    burst: bigint;
    fee_ceiling: bigint;
  };
  /** What the deployment made or read. */
  network: string;
  client: string;
  asset: string;
}

/** Everything that does not fit. Any of it would let tokens or coins get stuck, for good. */
export function misfits({
  bridge,
  escrow,
  network,
  client,
  asset,
}: Sides): string[] {
  const own = [escrow.token, escrow.operators, escrow.cosigners].sort();
  const checks: [boolean, string][] = [
    [bridge.client === client, "the bridge believes another client"],
    [bridge.escrow === escrow.address, "the bridge pays for another escrow"],
    [escrow.thruput === bridge.address, "the escrow pays for another bridge"],
    [escrow.network === network, "the escrow names another network"],
    [escrow.asset === asset, "the escrow names another asset"],
    [
      bridge.unpayable.join() === own.join(),
      "the bridge does not refuse what the escrow never pays",
    ],
    [
      bridge.minimum > escrow.fee_ceiling,
      "the smallest burn could be less than its fee",
    ],
    [
      bridge.maximum <= escrow.burst,
      "the largest burn could never be released",
    ],
    [
      bridge.maximum <= escrow.maximum,
      "a burn may be larger than any lock the escrow allows",
    ],
    [
      bridge.burst >= escrow.maximum,
      "the largest lock could never be paid on Thruput",
    ],
  ];
  return checks.filter(([fits]) => !fits).map(([, what]) => what);
}
