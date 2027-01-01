/**
 * The smallest fees of a gateway. A deposit costs one sweep of its address and a
 * withdrawal one release, and the account that pays them is paid out of these fees. So
 * they follow the price of gas, and the council sets them.
 */
import {
  type Keypair,
  nativeToScVal,
  Operation,
  scValToNative,
} from "@stellar/stellar-sdk";

import type { RouteSettings } from "./config.ts";
import type { Chain } from "./stellar.ts";

/** Gas of the vaults' calls, measured on local nodes. The dearest case of each. */
export const GAS = {
  /** Every deposit address is new, so every sweep is the first of its address. */
  ethereum: { sweep: 210_545n, release: 389_542n },
  starknet: {
    sweep: { l2: 182_033_040n, data: 736n },
    release: { l2: 180_981_920n, data: 512n },
  },
} as const;

/** The server's tip on Ethereum, in wei. */
const TIP = 100_000_000n;
/** Of a Solana transaction, in lamports: the signature, and 400,000 compute units at 10,000 microlamports. */
const SOLANA_TRANSACTION = 5_000n + 4_000n;
/** Bytes of the account that marks a deposit as swept. A release marks with an empty one. */
const SOLANA_MARKER = 73;

/** What one sweep and one release cost now, in the network's smallest unit. */
export interface Costs {
  sweep: bigint;
  release: bigint;
}

async function ask<T>(rpc: string, method: string, params: unknown[]) {
  const response = await fetch(rpc, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    signal: AbortSignal.timeout(30_000),
  });
  const { result, error } = (await response.json()) as {
    result?: T;
    error?: { message: string };
  };
  if (result === undefined)
    throw new Error(`${method}: ${error?.message ?? response.status}`);
  return result;
}

export async function costs(
  kind: RouteSettings["kind"],
  rpc: string,
): Promise<Costs> {
  if (kind === "ethereum") {
    const block = await ask<{ baseFeePerGas: string }>(
      rpc,
      "eth_getBlockByNumber",
      ["latest", false],
    );
    const price = BigInt(block.baseFeePerGas) + TIP;
    return {
      sweep: GAS.ethereum.sweep * price,
      release: GAS.ethereum.release * price,
    };
  }
  if (kind === "starknet") {
    type Price = { price_in_fri: string };
    const block = await ask<{ l2_gas_price: Price; l1_data_gas_price: Price }>(
      rpc,
      "starknet_getBlockWithTxHashes",
      ["latest"],
    );
    const cost = ({ l2, data }: { l2: bigint; data: bigint }) =>
      l2 * BigInt(block.l2_gas_price.price_in_fri) +
      data * BigInt(block.l1_data_gas_price.price_in_fri);
    return {
      sweep: cost(GAS.starknet.sweep),
      release: cost(GAS.starknet.release),
    };
  }
  const rent = async (bytes: number) =>
    BigInt(
      await ask<number>(rpc, "getMinimumBalanceForRentExemption", [bytes]),
    );
  return {
    sweep: (await rent(SOLANA_MARKER)) + SOLANA_TRANSACTION,
    release: (await rent(0)) + SOLANA_TRANSACTION,
  };
}

/** Units of the token, of which there are 10^7 in a coin. Rounded up. */
export function inUnits(amount: bigint, decimals: number): bigint {
  const each = 10n ** BigInt(decimals - 7);
  return (amount + each - 1n) / each;
}

/** `cost` with room for a price of gas that multiplies by `room`, up to two figures. */
export function proposed(cost: bigint, room: bigint): bigint {
  const wanted = cost * room;
  const digits = wanted.toString().length;
  const step = 10n ** BigInt(Math.max(digits - 2, 0));
  return ((wanted + step - 1n) / step) * step;
}

export interface Proposal {
  asset: string;
  cost: Costs;
  min_in: bigint;
  min_out: bigint;
  /** Whether both are at most the gateway's ceiling. */
  fits: boolean;
}

export async function propose(
  route: RouteSettings,
  room: bigint,
): Promise<Proposal> {
  const found = await costs(route.kind, route.rpc);
  const cost = {
    sweep: inUnits(found.sweep, route.decimals),
    release: inUnits(found.release, route.decimals),
  };
  const min_in = proposed(cost.sweep, room);
  const min_out = proposed(cost.release, room);
  const { fee_ceiling } = route.rules;
  return {
    asset: route.asset,
    cost,
    min_in,
    min_out,
    fits: min_in <= fee_ceiling && min_out <= fee_ceiling,
  };
}

/**
 * Has the council change the smallest fees of a gateway. Lower ones count at once, higher
 * ones after the notice that the gateway gives. Nothing is sent if they are already set or
 * announced, so this can be run again.
 */
export async function setFees(
  chain: Chain,
  gateway: string,
  council: { account: string; signers: Keypair[] },
  min_in: bigint,
  min_out: bigint,
): Promise<"unchanged" | "sent"> {
  type Fees = { min_in: bigint; min_out: bigint };
  // With nothing announced, what comes next is what holds now.
  const { next } = scValToNative(await chain.read(gateway, "fees")) as {
    next: Fees;
  };
  if (next.min_in === min_in && next.min_out === min_out) return "unchanged";
  const units = (n: bigint) => nativeToScVal(n, { type: "i128" });
  await chain.send(
    "set the fees",
    Operation.invokeContractFunction({
      contract: gateway,
      function: "set_fees",
      args: [units(min_in), units(min_out)],
    }),
    council.signers,
    undefined,
    council.account,
  );
  return "sent";
}
