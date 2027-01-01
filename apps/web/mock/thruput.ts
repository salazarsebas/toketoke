/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-member-access -- a stand-in handles loose JSON */
// XLM on Thruput as the mock tells it: what the server says, and as much of a Thruput node
// as signing and following a burn asks for. Invented, in the shapes of openapi.yaml.
import { addressFromHex, gasAmount, toHex0x } from "@thruputchain/client";

import { Bridge } from "../src/lib/thruput/bridge.ts";
import pinned from "./thruput.json" with { type: "json" };

export interface ThruputFaults {
  /** The server does not serve Thruput at all. */
  absent: boolean;
  /** The server names another escrow than the site was built with. */
  otherEscrow: boolean;
  /** Both directions as the server reports them. */
  status: "open" | "stopped" | "unavailable";
  lock: "completed" | "proving" | "unknown";
  burn: "completed" | "authorizing" | "on_hold" | "unknown";
  reason: "stopped" | "limit_reached" | "refused";
  /** The escrow holds nearly all that may exist on Thruput. */
  full: boolean;
  /** The escrow refuses a lock with its `TooMuch`. */
  tooMuch: boolean;
  /** The bridge asks another price for storage than the deployment file says. */
  price: boolean;
  /** The Thruput node is another network's. */
  node: "" | "other_network";
  /** What the node says of the burn's transaction. */
  receipt: "return" | "abort";
}

export const thruputFaults = (): ThruputFaults => ({
  absent: false,
  otherEscrow: false,
  status: "open",
  lock: "proving",
  burn: "authorizing",
  reason: "refused",
  full: false,
  tooMuch: false,
  price: false,
  node: "",
  receipt: "return",
});

export const THRUPUT = pinned;
export const BURN_NUMBER = 7;

const amount = (units: number | string) => ({
  units: String(units),
  decimals: 7,
});
const time = "2026-12-31T12:00:00Z";
const release = {
  chain: "stellar:testnet",
  hash: "ef".repeat(32),
  url: `https://stellar.expert/explorer/testnet/tx/${"ef".repeat(32)}`,
};

export function overview(f: ThruputFaults) {
  const direction = (fee: string) => ({
    status: f.status,
    reason:
      f.status === "open"
        ? null
        : f.status === "stopped"
          ? "stopped"
          : "chain_unread",
    until: f.status === "stopped" ? "2027-01-01T12:00:00Z" : null,
    available: amount("40000000000"),
    minimum_fee: amount(fee),
    next_minimum_fee: null,
  });
  return {
    stellar: {
      chain: "stellar:testnet",
      escrow: f.otherEscrow ? pinned.contracts.token : pinned.contracts.escrow,
      token: pinned.contracts.token,
      operators: pinned.contracts.operators,
      cosigners: pinned.contracts.cosigners,
    },
    thruput: {
      network: pinned.network,
      bridge: pinned.bridge_address,
      client: pinned.client_address,
    },
    limits: {
      minimum: amount(pinned.rules.minimum),
      maximum: amount(pinned.rules.maximum),
      burst: amount(pinned.rules.burst),
      per_day: amount(pinned.rules.per_day),
      ceiling: amount(pinned.rules.ceiling),
    },
    fee_basis_points: 10,
    locked: amount(
      f.full ? Number(pinned.rules.ceiling) - 30_000_000 : "1230000000",
    ),
    supply: amount("1200000000"),
    to_thruput: direction(pinned.rules.fee_min_out),
    to_stellar: direction(pinned.rules.fee_min_in),
    observed_at: time,
  };
}

export const lock = (
  id: string,
  f: ThruputFaults,
  sender: string,
  recipient: string,
) => ({
  id,
  status: f.lock,
  sender,
  recipient,
  sent: amount("50000000"),
  fee: amount("100000"),
  received: amount("49900000"),
  created_at: time,
  transaction: { ...release, hash: "cd".repeat(32), url: null },
});

export const burn = (
  number: number,
  f: ThruputFaults,
  sender: string,
  recipient: string,
) => ({
  number,
  status: f.burn,
  reason: f.burn === "on_hold" ? f.reason : null,
  sender,
  recipient,
  sent: amount("30000000"),
  fee: f.burn === "completed" ? amount("1000000") : null,
  received: f.burn === "completed" ? amount("29000000") : null,
  created_at: time,
  transaction: f.burn === "completed" ? release : null,
});

/** What the view `settings` returns, encoded as the arguments of `set_up` are. */
function view(burn: bigint): string {
  const word = new Uint8Array(32);
  const zero = 0n;
  const { calldata } = Bridge.v0_1.setUp.invocation(
    addressFromHex(`0x${pinned.bridge}`),
    gasAmount(1n),
    {
      settings: {
        client: addressFromHex(`0x${pinned.bridge}`),
        escrow: word as never,
        unpayable: [],
        minimum: zero,
        maximum: zero,
        burst: zero,
        per_day: zero,
        ceiling: zero,
        smallest: zero,
        deposits: {
          paid: zero,
          balance: zero,
          burn,
          reading: zero,
          allowance: zero,
        },
      },
    },
  );
  return toHex0x(calldata);
}

/** Base58 of 32 bytes, for the few values the node has to name. */
const BLOCK = pinned.client_address;

export async function node(
  request: Request,
  f: ThruputFaults,
  network: string,
  /** The return data of the wallet's call: three children. The number of the burn is in the middle one. */
  returned = `0x03010901${BURN_NUMBER.toString(16).padStart(2, "0")}0109`,
): Promise<Response> {
  const body = await request.json();
  const answer = ({ id, method, params }: any) => {
    const results: Record<string, unknown> = {
      getVersionInfo: {
        implementation: "mock",
        wireFormat: "14.0.0",
        supportedMethods: [
          "getVersionInfo",
          "getNetworkInfo",
          "getServerLimits",
          "getChainTip",
          "getTransactionStatus",
          "getTransactionReceipt",
          "simulateInvocation",
        ],
      },
      getNetworkInfo: {
        networkHash: f.node === "other_network" ? BLOCK : network,
      },
      getServerLimits: {
        maxCursorBytes: "100",
        maxEventsPerPage: 10,
        maxSimulationCalldataBytes: "65536",
        maxSimulationGas: "1000000000",
        maxTransactionsPerPage: 10,
      },
      simulateInvocation: {
        events: [],
        gasUsed: "1000",
        output: {
          result: "return",
          returnData: view(
            BigInt(pinned.deposits.bridge.burn) + (f.price ? 1n : 0n),
          ),
        },
        stateBlockHeight: "500",
      },
      getChainTip: { blockHeight: "500", blockHash: BLOCK },
      getTransactionStatus: { status: "committed", blockHeight: "501" },
      getTransactionReceipt: {
        blockHeight: "501",
        events: [],
        execution:
          f.receipt === "return"
            ? { result: "return", returnData: returned }
            : { result: "abort", abortData: "0x" },
        gasUsed: "1000",
        transactionHash: params?.transactionHash,
      },
    };
    return method in results
      ? { jsonrpc: "2.0", id, result: results[method] }
      : { jsonrpc: "2.0", id, error: { code: -32601, message: method } };
  };
  return Response.json(
    Array.isArray(body) ? body.map(answer) : answer(body as never),
  );
}
