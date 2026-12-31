/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access -- a stand-in handles loose JSON and XDR */
// Everything the mock says is invented, in the shapes of docs/api/openapi.yaml.
import { createHash } from "node:crypto";

import { Keypair } from "@stellar/stellar-sdk";

import { segwitAddress } from "../../../packages/sdk/src/address.ts";
import {
  type BitcoinNetwork,
  chains,
} from "../../../packages/sdk/src/chains.ts";
import { depositAddress } from "../../../packages/sdk/src/deposit.ts";
import {
  transferSalt,
  withdrawalRequest,
} from "../../../packages/sdk/src/withdrawal.ts";
import keys from "../../../packages/sdk/test/keys.json" with { type: "json" };

export type Json = Record<string, any>;

export const BRIDGE = keys.bridge;
/** A key made from a public string: it protects nothing, and the fake wallet signs with it. */
export const WALLET = Keypair.fromRawEd25519Seed(
  createHash("sha256").update("toketoke mock wallet").digest(),
);
export const USER = WALLET.publicKey();
export const OTHER = keys.attacker;
export const ISSUER = keys.attacker;
export const TOKEN_CONTRACT = keys.attackerContract;
/** The same switch as the build's. */
export const NETWORK: BitcoinNetwork =
  process.env.PUBLIC_BITCOIN_NETWORK === "regtest" ? "regtest" : "signet";
const LAB = NETWORK === "regtest";
export const REFUND = segwitAddress(
  0,
  Buffer.from("751e76e8199196d454941c45d1b3a323f1433bd6", "hex"),
  NETWORK,
);
export const BTC = LAB ? chains.bitcoinRegtest : chains.bitcoinSignet;
const BITCOIN_NAME = LAB ? "Bitcoin regtest" : "Bitcoin signet";
export const XLM = "stellar:testnet";
export const VAULT = {
  version: 1,
  operators: { threshold: 5, keys: keys.operators },
  cosigners: { threshold: 2, keys: keys.cosigners },
  refundAfter: 4320,
};

export interface Faults {
  /** Paths that answer 503. */
  down: string[];
  account: "ready" | "no_trustline" | "missing";
  create:
    | ""
    | "wrong_address"
    | "wrong_call"
    | "wrong_amount"
    | "amount_above_maximum"
    | "rate_limited"
    | "unavailable";
  paused: boolean;
  stopped: boolean;
  short: boolean;
  simulate: boolean;
  fail: boolean;
  empty: boolean;
  /** A hacked server: the sentence it writes wherever it has words of its own. */
  lure: string;
  /** It names another token, other contracts or other signing keys. */
  other_token: boolean;
  other_ids: boolean;
  other_keys: boolean;
  /** Stellar refuses to take a transaction now, or does not say what became of it. */
  busy: boolean;
  lost: "" | "pending" | "expired";
}

export const noFaults = (): Faults => ({
  down: [],
  account: "ready",
  create: "",
  paused: false,
  stopped: false,
  short: false,
  simulate: false,
  fail: false,
  empty: false,
  lure: "",
  other_token: false,
  other_ids: false,
  other_keys: false,
  busy: false,
  lost: "",
});

export const sats = (n: number | bigint) => ({ units: String(n), decimals: 8 });
export const units = (n: number | bigint) => ({
  units: String(n),
  decimals: 7,
});
const now = () => new Date().toISOString();
const before = (seconds: number) =>
  new Date(Date.now() - seconds * 1000).toISOString();

export function feeOf(total: bigint): bigint {
  return total / 1000n > 500n ? total / 1000n : 500n;
}

const inSats = (a: Json) => BigInt(a.units) * 10n ** BigInt(8 - a.decimals);
const on = (chain: string, n: bigint) =>
  chain === XLM ? units(n / 10n) : sats(n);

export function quote(request: Json): Json {
  const total = inSats(request.amount);
  const fee = feeOf(total);
  return {
    asset: "btc",
    direction: request.destination_chain === XLM ? "deposit" : "withdrawal",
    send: request.amount,
    fee: on(request.destination_chain, fee),
    receive: on(request.destination_chain, total - fee),
    estimated_seconds: 1800,
  };
}

export function routes(faults: Faults): Json[] {
  return (["deposit", "withdrawal"] as const).map((direction) => {
    const [from, to] = direction === "deposit" ? [BTC, XLM] : [XLM, BTC];
    return {
      asset: "btc",
      direction,
      source_chain: from,
      destination_chain: to,
      status: faults.paused ? "paused" : "open",
      reason: faults.paused ? faults.lure || "stopped" : null,
      minimum: on(from, direction === "deposit" ? 5000n : 5500n),
      maximum: on(from, 300_000_000n),
      available: on(from, faults.paused ? 0n : 250_000_000n),
      fee: { basis_points: 10, minimum: on(to, 500n) },
      source_confirmations: direction === "deposit" ? 3 : 1,
      destination_confirmations: direction === "deposit" ? 1 : 3,
      estimated_seconds: 1800,
    };
  });
}

export function assets(faults: Faults = noFaults()): Json[] {
  return [
    {
      id: "btc",
      symbol: "BTC",
      name: "Bitcoin",
      deployments: [
        {
          chain: BTC,
          chain_name: BITCOIN_NAME,
          kind: "native",
          reference: null,
          decimals: 8,
        },
        {
          chain: XLM,
          chain_name: "Stellar testnet",
          kind: "stellar_asset",
          reference: `tkBTC:${faults.other_token ? USER : ISSUER}`,
          contract: TOKEN_CONTRACT,
          decimals: 7,
        },
      ],
    },
  ];
}

export function reserves(faults: Faults): Json[] {
  return [
    {
      asset: "btc",
      external_chain: BTC,
      status: faults.short ? "short" : "covered",
      locked: {
        amount: sats(faults.short ? 90_000_000 : 124_500_000),
        height: 231906,
        observed_at: before(40),
        addresses: faults.empty ? [] : [REFUND],
      },
      issued: {
        amount: units(12_000_000),
        height: 4181963,
        observed_at: before(5),
        contract: TOKEN_CONTRACT,
      },
      in_transit: { deposits: sats(1_000_000), withdrawals: sats(2_000_000) },
    },
  ];
}

export function status(faults: Faults): Json {
  const direction = (name: string, stopped: boolean) => ({
    asset: "btc",
    direction: name,
    status: stopped ? "stopped" : "open",
    since: stopped ? before(600) : before(90_000),
    stopped_by: stopped ? OTHER : null,
    until:
      stopped && name === "withdrawal"
        ? new Date(Date.now() + 80_000_000).toISOString()
        : null,
    reason: stopped ? "stopped" : null,
    available: sats(stopped ? 0 : 250_000_000),
    maximum: sats(300_000_000),
    total_remaining: name === "deposit" ? sats(9_875_500_000) : null,
  });
  const member = (role: string, i: number, key: string) => ({
    role,
    name: role === "operator" ? `Mock operator ${i + 1}` : null,
    account: i % 2 ? OTHER : USER,
    key,
    last_signed_at: i === 6 ? null : before(300 * (i + 1)),
    last_signed_url: i === 6 ? null : "https://stellar.expert/explorer/testnet",
  });
  return {
    status: faults.stopped ? "degraded" : "operational",
    checked_at: before(4),
    contracts: {
      bridge: faults.other_ids ? TOKEN_CONTRACT : BRIDGE,
      bitcoin_client: TOKEN_CONTRACT,
      guardian_registry: TOKEN_CONTRACT,
      issuer: TOKEN_CONTRACT,
      token: TOKEN_CONTRACT,
    },
    directions: [
      direction("deposit", faults.stopped),
      direction("withdrawal", faults.stopped),
    ],
    chains: [
      {
        chain: BTC,
        name: BITCOIN_NAME,
        status: "operational",
        height: 231906,
        block_time: before(380),
        observed_at: before(8),
        light_client_height: 231905,
      },
      {
        chain: XLM,
        name: "Stellar testnet",
        status: "operational",
        height: 4181963,
        block_time: before(4),
        observed_at: before(3),
      },
    ],
    guardians: {
      set: 1,
      vault_version: 1,
      members: [
        ...VAULT.operators.keys.map((k, i) =>
          member(
            "operator",
            i,
            faults.other_keys && !i ? `02${"11".repeat(32)}` : k,
          ),
        ),
        ...VAULT.cosigners.keys.map((k, i) => member("cosigner", i, k)),
      ],
    },
  };
}

let counter = 0;

export async function create(request: Json, faults: Faults): Promise<Json> {
  const id = `tr_mock${String(++counter).padStart(12, "0")}${Date.now().toString(36)}`;
  const deposit = request.destination_chain === XLM;
  const total = inSats(request.amount);
  const fee = feeOf(total);
  let next: Json;
  if (deposit) {
    const own = await depositAddress(
      {
        bridge: BRIDGE,
        recipient:
          faults.create === "wrong_address" ? OTHER : request.recipient,
        refundAddress: request.refund_address,
        salt: counter,
        bitcoinNetwork: NETWORK,
      },
      VAULT,
    );
    next = {
      type: "send_to_address",
      amount:
        faults.create === "wrong_amount" ? sats(total * 10n) : request.amount,
      deposit_address: {
        address: own.address,
        recipient: request.recipient,
        refund_address: request.refund_address,
        minimum: sats(5000),
        derivation: { type: "bitcoin_p2wsh", version: 1, salt: counter },
      },
    };
  } else {
    const call = await withdrawalRequest({
      bridge: BRIDGE,
      owner: request.sender,
      recipient: request.recipient,
      salt: await transferSalt(id),
      bitcoinNetwork: NETWORK,
      units:
        BigInt(request.amount.units) *
        (faults.create === "wrong_call" ? 10n : 1n),
    });
    next = {
      type: "invoke_stellar_contract",
      chain: XLM,
      contract: call.contract,
      function: call.function,
      arguments: call.arguments,
    };
  }
  const at = now();
  return {
    id,
    version: 1,
    direction: deposit ? "deposit" : "withdrawal",
    asset: "btc",
    source_chain: request.source_chain,
    destination_chain: request.destination_chain,
    status: "awaiting_funds",
    step: null,
    final: false,
    reason: null,
    amounts: {
      sent: null,
      fee: on(request.destination_chain, fee),
      expected: on(request.destination_chain, total - fee),
      received: null,
    },
    sender: request.sender ?? null,
    recipient: request.recipient,
    refund_address: request.refund_address ?? request.sender,
    next_action: next,
    source_transaction: null,
    destination_transaction: null,
    refund_transaction: null,
    message_id: null,
    estimated_completion_at: null,
    expires_at: new Date(Date.now() + 86_400_000).toISOString(),
    created_at: at,
    updated_at: at,
    history: [
      {
        version: 1,
        status: "awaiting_funds",
        step: null,
        reason: null,
        transaction: null,
        detail: "Transfer created.",
        at,
      },
    ],
  };
}

export const transaction = (chain: string, confirmations: number): Json => ({
  chain,
  hash: (chain === BTC ? "4f3a" : "9b1c").repeat(16),
  index: 0,
  confirmations,
  required_confirmations: chain === BTC ? 3 : 1,
  url:
    chain !== BTC
      ? `https://stellar.expert/explorer/testnet/tx/${"9b1c".repeat(16)}`
      : LAB
        ? null
        : `https://mempool.space/signet/tx/${"4f3a".repeat(16)}`,
});

/** A change of a transfer, as the server's worker would make it. */
export function advance(t: Json, change: Json, detail: string): void {
  Object.assign(t, { reason: null, step: null, next_action: null }, change);
  t.final = ["completed", "refunded", "expired"].includes(t.status);
  if (t.source_transaction && !t.amounts.sent) {
    const net = inSats(t.amounts.expected) + inSats(t.amounts.fee);
    t.amounts.sent = on(t.source_chain, net);
  }
  if (t.status === "completed") t.amounts.received = t.amounts.expected;
  t.version += 1;
  t.updated_at = now();
  t.history.push({
    version: t.version,
    status: t.status,
    step: t.step,
    reason: t.reason,
    transaction: t.destination_transaction ?? t.source_transaction,
    detail,
    at: t.updated_at,
  });
}
