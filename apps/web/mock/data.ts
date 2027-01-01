/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access -- a stand-in handles loose JSON and XDR */
// Everything the mock says is invented, in the shapes of docs/api/openapi.yaml.
import { createHash } from "node:crypto";

import { keccak_256 } from "@noble/hashes/sha3";
import { Address, Keypair, nativeToScVal, xdr } from "@stellar/stellar-sdk";

import { segwitAddress } from "../../../packages/sdk/src/address.ts";
import {
  type BitcoinNetwork,
  chains,
} from "../../../packages/sdk/src/chains.ts";
import { depositAddress } from "../../../packages/sdk/src/deposit.ts";
import {
  parseAddress,
  refundCall,
  vaultAddress,
  vaultCommit,
} from "../../../packages/sdk/src/vaults.ts";
import {
  transferSalt,
  withdrawalId,
  withdrawalRequest,
} from "../../../packages/sdk/src/withdrawal.ts";
import keys from "../../../packages/sdk/test/keys.json" with { type: "json" };
import type { RouteSettings as VaultRoute } from "../src/lib/config.ts";
import settings from "./routes.json" with { type: "json" };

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
export const ROUTES = settings as unknown as VaultRoute[];
const routeOf = (asset: string) => ROUTES.find((r) => r.asset === asset);
export const ASSETS = ["btc", ...ROUTES.map((r) => r.asset)];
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
    | "wrong_recipient"
    | "wrong_contract"
    | "wrong_function"
    | "wrong_refund"
    | "wrong_memo"
    | "amount_above_maximum"
    | "rate_limited"
    | "unavailable";
  paused: boolean;
  /** Assets whose directions are closed, or whose route the server does not have at all. */
  closed: string[];
  off: string[];
  stopped: boolean;
  short: boolean;
  simulate: boolean;
  fail: boolean;
  empty: boolean;
  /** A hacked server: the sentence it writes wherever it has words of its own. */
  lure: string;
  /** The gateways on Stellar belong to another vault than the pinned one. */
  other_vault: boolean;
  /** It names another token, other contracts or other signing keys. */
  other_token: boolean;
  other_ids: boolean;
  other_keys: boolean;
  /** Stellar refuses to take a transaction now, or does not say what became of it. */
  busy: boolean;
  lost: "" | "pending" | "expired";
  /** A higher smallest fee is announced for every vault. */
  fee_rise: boolean;
  /** A change of every vault's keys is signed and has not taken effect. */
  keys_pending: "" | "guardians" | "recovery";
}

export const noFaults = (): Faults => ({
  down: [],
  account: "ready",
  create: "",
  paused: false,
  closed: [],
  off: [],
  stopped: false,
  short: false,
  simulate: false,
  fail: false,
  empty: false,
  lure: "",
  other_vault: false,
  other_token: false,
  other_ids: false,
  other_keys: false,
  busy: false,
  lost: "",
  fee_rise: false,
  keys_pending: "",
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

export const amountOf = (n: bigint, decimals: number) => ({
  units: String(n),
  decimals,
});

/** The same value counted with other decimals. */
const scale = (a: Json, decimals: number): bigint =>
  decimals >= a.decimals
    ? BigInt(a.units) * 10n ** BigInt(decimals - a.decimals)
    : BigInt(a.units) / 10n ** BigInt(a.decimals - decimals);

const decimalsOn = (asset: string, chain: string) =>
  chain === XLM ? 7 : (routeOf(asset)?.decimals ?? 8);

const on = (asset: string, chain: string, from: Json) =>
  amountOf(scale(from, decimalsOn(asset, chain)), decimalsOn(asset, chain));

/** The smallest fee of a gateway for a transfer that goes to `to`. */
const smallest = (route: VaultRoute, to: string): bigint =>
  BigInt(to === XLM ? route.rules.fee_min_in : route.rules.fee_min_out);

/** What the bridge keeps, in the decimals of the chain that is paid. */
function feeFor(asset: string, to: string, send: Json): Json {
  const route = routeOf(asset);
  if (!route) return on(asset, to, amountOf(feeOf(scale(send, 8)), 8));
  const units = scale(send, 7);
  const part = (units * BigInt(route.rules.fee_ppm)) / 1_000_000n;
  const least = smallest(route, to);
  return on(asset, to, amountOf(part > least ? part : least, 7));
}

const SECONDS: Record<string, number> = {
  btc: 1800,
  eth: 1200,
  sol: 60,
  strk: 60,
};

export function quote(request: Json): Json {
  const { asset, destination_chain: to, amount } = request;
  const fee = feeFor(asset, to, amount);
  return {
    // Of a withdrawal to a vault: what the signature allows the gateway to keep.
    ...(routeOf(asset) && to !== XLM && { max_fee: fee }),
    asset,
    direction: to === XLM ? "deposit" : "withdrawal",
    send: amount,
    fee,
    receive: amountOf(
      scale(amount, decimalsOn(asset, to)) - BigInt(fee.units),
      decimalsOn(asset, to),
    ),
    estimated_seconds: SECONDS[asset] ?? 1800,
  };
}

export function routes(faults: Faults): Json[] {
  return ASSETS.filter((a) => !faults.off.includes(a)).flatMap((asset) => {
    const vault = routeOf(asset);
    const chain = vault?.chain ?? BTC;
    return (["deposit", "withdrawal"] as const).map((direction) => {
      const [from, to] = direction === "deposit" ? [chain, XLM] : [XLM, chain];
      const paused = faults.paused || faults.closed.includes(asset);
      // Limits of a vault are in units of the token, the ones of Bitcoin in satoshis.
      const limit = (n: string | bigint) =>
        on(asset, from, amountOf(BigInt(n), vault ? 7 : 8));
      const rules = vault?.rules;
      return {
        asset,
        direction,
        source_chain: from,
        destination_chain: to,
        status: paused ? "paused" : "open",
        reason: paused ? faults.lure || "stopped" : null,
        minimum: limit(
          rules
            ? direction === "deposit"
              ? rules.minimum
              : rules.withdrawal_minimum
            : direction === "deposit"
              ? 5000n
              : 5500n,
        ),
        maximum: limit(rules?.maximum ?? 300_000_000n),
        available: limit(
          paused
            ? 0n
            : rules
              ? (BigInt(rules.maximum) * 5n) / 6n
              : 250_000_000n,
        ),
        fee: {
          basis_points: 10,
          minimum: on(
            asset,
            to,
            vault ? amountOf(smallest(vault, to), 7) : amountOf(BigInt(500), 8),
          ),
          next:
            vault && faults.fee_rise
              ? {
                  minimum: on(asset, to, amountOf(smallest(vault, to) * 2n, 7)),
                  from: new Date(Date.now() + 72_000_000).toISOString(),
                }
              : null,
        },
        source_confirmations: direction === "deposit" ? (vault ? 1 : 3) : 1,
        destination_confirmations: direction === "deposit" || vault ? 1 : 3,
        estimated_seconds: SECONDS[asset],
      };
    });
  });
}

const vaultAsset = (r: VaultRoute) => ({
  id: r.asset,
  symbol: r.symbol,
  name: r.name,
  deployments: [
    {
      chain: r.chain,
      chain_name: r.chain_name,
      kind: "native",
      reference: null,
      decimals: r.decimals,
    },
    {
      chain: XLM,
      chain_name: "Stellar testnet",
      kind: "stellar_asset",
      reference: r.token_asset,
      contract: r.contracts.token,
      decimals: 7,
    },
  ],
});

export function assets(faults: Faults = noFaults()): Json[] {
  const others = ROUTES.filter((r) => !faults.off.includes(r.asset));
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
    ...others.map(vaultAsset),
  ];
}

function vaultReserve(r: VaultRoute, faults: Faults): Json {
  const coins = (units: bigint) => on(r.asset, r.chain, amountOf(units, 7));
  const issued = BigInt(r.rules.maximum) * 3n;
  return {
    asset: r.asset,
    external_chain: r.chain,
    status: faults.short ? "short" : "covered",
    locked: {
      // What is on the way is in the vault already, so a covered one holds it too.
      amount: coins(faults.short ? issued / 2n : issued + issued / 40n),
      height: 7_412_880,
      observed_at: before(40),
      addresses: faults.empty ? [] : [r.vault_address],
    },
    issued: {
      amount: units(faults.empty ? 0n : issued),
      height: 4181963,
      observed_at: before(5),
      contract: r.contracts.token,
    },
    in_transit: { deposits: coins(issued / 50n), withdrawals: coins(0n) },
  };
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
    ...ROUTES.filter((r) => !faults.off.includes(r.asset)).map((r) =>
      vaultReserve(r, faults),
    ),
  ];
}

export function status(faults: Faults): Json {
  const direction = (asset: string, name: string) => {
    const vault = routeOf(asset);
    const stopped = faults.stopped || faults.closed.includes(asset);
    const units = (n: string | bigint) =>
      vault ? amountOf(BigInt(n), 7) : sats(BigInt(n));
    return {
      asset,
      direction: name,
      status: stopped ? "stopped" : "open",
      since: stopped ? before(600) : before(90_000),
      stopped_by: stopped ? OTHER : null,
      until:
        stopped && name === "withdrawal"
          ? new Date(Date.now() + 80_000_000).toISOString()
          : null,
      reason: stopped ? "stopped" : null,
      available: units(stopped ? 0n : (vault?.rules.maximum ?? 250_000_000n)),
      maximum: units(vault?.rules.maximum ?? 300_000_000n),
      total_remaining:
        name === "deposit" && !vault ? sats(9_875_500_000) : null,
    };
  };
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
    directions: ASSETS.filter((a) => !faults.off.includes(a)).flatMap((a) => [
      direction(a, "deposit"),
      direction(a, "withdrawal"),
    ]),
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
      ...ROUTES.filter((r) => !faults.off.includes(r.asset)).map((r) => ({
        chain: r.chain,
        name: r.chain_name,
        status: "operational",
        height: 7_412_880,
        block_time: before(12),
        observed_at: before(6),
      })),
    ],
    vaults: ROUTES.filter((r) => !faults.off.includes(r.asset)).map((r) => ({
      asset: r.asset,
      set: faults.keys_pending ? 2 : 1,
      pending: faults.keys_pending
        ? {
            kind: faults.keys_pending,
            ready_at:
              faults.keys_pending === "recovery"
                ? new Date(Date.now() + 900_000_000).toISOString()
                : null,
          }
        : null,
    })),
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

type Fault = Faults["create"];

const hex32 = (hex: string) =>
  nativeToScVal(Buffer.from(hex, "hex"), { type: "bytes" });
const base64 = (value: xdr.ScVal) => value.toXDR("base64");

async function vaultDeposit(
  route: VaultRoute,
  request: Json,
  fault: Fault,
): Promise<Json> {
  const salt = ++counter;
  const recipient =
    fault === "wrong_recipient" ? OTHER : (request.recipient as string);
  const gateway =
    fault === "wrong_contract" ? TOKEN_CONTRACT : route.contracts.gateway;
  // The vault's own address stands for any that is not the person's.
  const refundAddress =
    fault === "wrong_refund"
      ? route.vault_address
      : (request.refund_address as string);
  const memo =
    fault === "wrong_memo" ? "7" : (request.memo as string | undefined);
  const terms = {
    gateway,
    recipient,
    salt,
    chain: route.chain,
    refundAddress,
    ...(memo !== undefined && { memo }),
  };
  const own = await vaultCommit(terms);
  const another = await vaultCommit({ ...terms, salt: salt + 1 });
  const amount = request.amount as Json;
  return {
    type: "send_to_address",
    amount:
      fault === "wrong_amount"
        ? amountOf(BigInt(amount.units) * 10n, amount.decimals)
        : amount,
    deposit_address: {
      address: await vaultAddress(
        route,
        fault === "wrong_address" ? another.commit : own.commit,
      ),
      recipient,
      refund_address: refundAddress,
      minimum: on(
        route.asset,
        route.chain,
        amountOf(BigInt(route.rules.minimum), 7),
      ),
      derivation: {
        type: "vault",
        salt,
        memo: own.memo,
        refund: own.refund,
        inner: own.inner,
        commit: own.commit,
      },
    },
    refund: await refundCall(route, own),
  };
}

async function vaultWithdrawal(
  route: VaultRoute,
  id: string,
  request: Json,
  fault: Fault,
): Promise<Json> {
  const { sender, recipient, amount } = request;
  const units = BigInt(amount.units) * (fault === "wrong_call" ? 10n : 1n);
  const word =
    fault === "wrong_recipient"
      ? "11".repeat(32)
      : Buffer.from(await parseAddress(route.chain, recipient)).toString("hex");
  return {
    type: "invoke_stellar_contract",
    chain: XLM,
    contract:
      fault === "wrong_contract" ? TOKEN_CONTRACT : route.contracts.gateway,
    function: fault === "wrong_function" ? "collect" : "withdraw",
    arguments: [
      { name: "owner", value: base64(new Address(sender).toScVal()) },
      { name: "salt", value: base64(hex32(await transferSalt(id))) },
      {
        name: "units",
        value: base64(nativeToScVal(units, { type: "i128" })),
      },
      { name: "recipient", value: base64(hex32(word)) },
      {
        name: "max_fee",
        value: base64(
          nativeToScVal(
            BigInt(feeFor(route.asset, route.chain, amount).units) /
              10n ** BigInt(route.decimals - 7),
            { type: "i128" },
          ),
        ),
      },
    ],
  };
}

async function bitcoinAction(
  id: string,
  request: Json,
  fault: Fault,
): Promise<Json> {
  if (request.destination_chain === XLM) {
    const salt = ++counter;
    const own = await depositAddress(
      {
        bridge: BRIDGE,
        recipient:
          fault === "wrong_address" || fault === "wrong_recipient"
            ? OTHER
            : request.recipient,
        refundAddress: request.refund_address,
        salt,
        bitcoinNetwork: NETWORK,
      },
      VAULT,
    );
    return {
      type: "send_to_address",
      amount:
        fault === "wrong_amount"
          ? sats(BigInt(request.amount.units) * 10n)
          : request.amount,
      deposit_address: {
        address: own.address,
        recipient: request.recipient,
        refund_address: request.refund_address,
        minimum: sats(5000),
        derivation: { type: "bitcoin_p2wsh", version: 1, salt },
      },
    };
  }
  const call = await withdrawalRequest({
    bridge: BRIDGE,
    owner: request.sender,
    recipient: request.recipient,
    salt: await transferSalt(id),
    bitcoinNetwork: NETWORK,
    units: BigInt(request.amount.units) * (fault === "wrong_call" ? 10n : 1n),
  });
  return {
    type: "invoke_stellar_contract",
    chain: XLM,
    contract: fault === "wrong_contract" ? TOKEN_CONTRACT : call.contract,
    function: fault === "wrong_function" ? "cancel" : call.function,
    arguments: call.arguments,
  };
}

export async function create(
  request: Json,
  faults: Faults,
  id = `tr_mock${String(++counter).padStart(12, "0")}${Date.now().toString(36)}`,
): Promise<Json> {
  const { asset, destination_chain: to } = request;
  const deposit = to === XLM;
  const route = routeOf(asset);
  const fee = feeFor(asset, to, request.amount);
  const next = !route
    ? await bitcoinAction(id, request, faults.create)
    : deposit
      ? await vaultDeposit(route, request, faults.create)
      : await vaultWithdrawal(route, id, request, faults.create);
  // The way back is a field of the transfer, not of what has to be done next.
  const { refund = null, ...action } = next;
  const at = now();
  return {
    id,
    version: 1,
    direction: deposit ? "deposit" : "withdrawal",
    asset,
    source_chain: request.source_chain,
    destination_chain: to,
    status: "awaiting_funds",
    step: null,
    final: false,
    reason: null,
    amounts: {
      sent: null,
      fee,
      expected: amountOf(
        scale(request.amount, decimalsOn(asset, to)) - BigInt(fee.units),
        decimalsOn(asset, to),
      ),
      received: null,
    },
    sender: request.sender ?? null,
    recipient: request.recipient,
    refund_address: request.refund_address ?? request.sender ?? null,
    next_action: action,
    refund,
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

const BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/** A transaction id as each network writes it. */
function hashOn(chain: string): string {
  if (chain === XLM) return "9b1c".repeat(16);
  if (chain.startsWith("eip155:")) return `0x${"7ad2".repeat(16)}`;
  if (chain.startsWith("starknet:")) return `0x${"05e1".repeat(16)}`;
  if (chain.startsWith("solana:")) return BASE58.slice(9, 53).repeat(2);
  return "4f3a".repeat(16);
}

export const transaction = (chain: string, confirmations: number): Json => ({
  chain,
  hash: hashOn(chain),
  index: 0,
  confirmations,
  required_confirmations: chain === BTC ? 3 : 1,
  url:
    chain === XLM
      ? `https://stellar.expert/explorer/testnet/tx/${hashOn(chain)}`
      : chain !== BTC || LAB
        ? null
        : `https://mempool.space/signet/tx/${hashOn(chain)}`,
});

/** A change of a transfer, as the server's worker would make it. */
export function advance(t: Json, change: Json, detail: string): void {
  Object.assign(t, { reason: null, step: null, next_action: null }, change);
  t.final = ["completed", "refunded", "expired"].includes(t.status);
  // Gone once the vault shows that it swept the address.
  if (["authorizing", "settling", "completed", "refunded"].includes(t.status))
    t.refund = null;
  if (t.source_transaction && !t.amounts.sent) {
    const { expected, fee } = t.amounts;
    const total = amountOf(
      BigInt(expected.units) + BigInt(fee.units),
      expected.decimals,
    );
    t.amounts.sent = on(t.asset, t.source_chain, total);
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

/** Every state that a transfer of each kind goes through. */
function states(t: Json): [string, Json][] {
  const source = transaction(t.source_chain, t.source_chain === BTC ? 3 : 1);
  const destination = transaction(
    t.destination_chain,
    t.destination_chain === BTC ? 3 : 1,
  );
  const moved = { source_transaction: source };
  const paid = { ...moved, destination_transaction: destination };
  const own = t.asset === "btc";
  const deposit = t.direction === "deposit";
  const list: [string, Json][] = [
    ["awaiting", {}],
    ["authorizing", { ...moved, status: "authorizing" }],
    ["settling", { ...paid, status: "settling" }],
    ["completed", { ...paid, status: "completed" }],
    [
      "onhold",
      { ...moved, status: "on_hold", reason: "guardians_unavailable" },
    ],
    ["expired", { status: "expired" }],
  ];
  if (deposit)
    list.push(
      ["confirming", { ...moved, status: "confirming", step: "confirming" }],
      [
        "action",
        {
          ...moved,
          status: "action_required",
          reason: "trustline_missing",
          next_action: {
            type: "add_trustline",
            chain: XLM,
            account: t.recipient,
            asset: `tk${t.asset.toUpperCase()}:${ISSUER}`,
          },
        },
      ],
    );
  if (own && deposit) list.push(["refunded", { ...moved, status: "refunded" }]);
  return list;
}

const RECIPIENTS: Record<string, () => string> = {
  btc: () => REFUND,
  eth: () => "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
  sol: () => "4Nd1mBQtrMJVYVfKf2PJy9NZUZdTAsp7D4xWLs4gDB4T",
  strk: () => `0x04${"a3f4".repeat(16).slice(2)}`,
};

/** A transfer of every asset, direction and state, with ids that stay the same. */
export async function seed(): Promise<Json[]> {
  const made: Json[] = [];
  for (const asset of ASSETS) {
    const chain = routeOf(asset)?.chain ?? BTC;
    for (const deposit of [true, false]) {
      const [from, to] = deposit ? [chain, XLM] : [XLM, chain];
      const decimals = decimalsOn(asset, from);
      const request: Json = {
        asset,
        source_chain: from,
        destination_chain: to,
        amount: amountOf(
          (asset === "strk" ? 5000n : 1n) * 10n ** BigInt(decimals - 2),
          decimals,
        ),
        recipient: deposit ? USER : RECIPIENTS[asset]!(),
        ...(deposit
          ? asset === "btc"
            ? { refund_address: REFUND }
            : { refund_address: RECIPIENTS[asset]!() }
          : { sender: USER }),
      };
      const names = states({
        ...request,
        direction: deposit ? "deposit" : "withdrawal",
      }).map(([name]) => name);
      for (const name of names) {
        const id = `tr_seed${asset}${deposit ? "in" : "out"}${name}`.padEnd(
          24,
          "0",
        );
        const t = await create(request, noFaults(), id);
        const change = states(t).find(([n]) => n === name)![1];
        if (name !== "awaiting") advance(t, change, change.status);
        if (name === "authorizing" && !deposit)
          t.message_id = await withdrawalId(USER, await transferSalt(id));
        made.push(t);
      }
    }
  }
  return made;
}

/** The instance of a route's gateway on Stellar, as the RPC would hand it out. */
export function gatewayEntry(route: VaultRoute, faults: Faults) {
  const symbol = (text: string) => xdr.ScVal.scvSymbol(text);
  const word = (hex: string) => hex32(hex);
  const type = keccak_256("Asset(bytes32 network,bytes token)");
  const asset = keccak_256(
    Buffer.concat([
      type,
      Buffer.from(route.network, "hex"),
      keccak_256(Buffer.from(route.coin, "hex")),
    ]),
  );
  // A struct is a map with its fields in order.
  const struct = (fields: [string, xdr.ScVal][]) =>
    xdr.ScVal.scvMap(
      fields.map(
        ([name, val]) => new xdr.ScMapEntry({ key: symbol(name), val }),
      ),
    );
  const number = (n: bigint, type: "i128" | "u64" = "i128") =>
    nativeToScVal(n, { type });
  const config = struct([
    ["asset", word(Buffer.from(asset).toString("hex"))],
    ["fee_ceiling", number(BigInt(route.rules.fee_ceiling))],
    ["fee_delay", number(BigInt(route.rules.fee_delay), "u64")],
    ["fee_ppm", number(BigInt(route.rules.fee_ppm))],
    ["maximum", number(BigInt(route.rules.maximum))],
    ["minimum", number(BigInt(route.rules.minimum))],
    ["network", word(route.network)],
    ["token", new Address(route.contracts.token).toScVal()],
    ["vault", word(faults.other_vault ? "33".repeat(32) : route.vault)],
  ]);
  const fees = (times: bigint) =>
    struct([
      ["min_in", number(BigInt(route.rules.fee_min_in) * times)],
      ["min_out", number(BigInt(route.rules.fee_min_out) * times)],
    ]);
  const plan = struct([
    ["current", fees(1n)],
    [
      "from",
      number(
        faults.fee_rise ? BigInt(Math.floor(Date.now() / 1000) + 72_000) : 0n,
        "u64",
      ),
    ],
    ["next", fees(faults.fee_rise ? 2n : 1n)],
  ]);
  const contract = new Address(route.contracts.gateway).toScAddress();
  const key = xdr.ScVal.scvLedgerKeyContractInstance();
  const durability = xdr.ContractDataDurability.persistent;
  const val = xdr.ScVal.scvContractInstance(
    new xdr.ScContractInstance({
      executable: xdr.ContractExecutable.contractExecutableStellarAsset(),
      storage: [
        new xdr.ScMapEntry({
          key: xdr.ScVal.scvVec([symbol("Config")]),
          val: config,
        }),
        new xdr.ScMapEntry({
          key: xdr.ScVal.scvVec([symbol("Fees")]),
          val: plan,
        }),
      ],
    }),
  );
  const data = new xdr.ContractDataEntry({
    ext: xdr.ExtensionPoint.v0(),
    contract,
    key,
    durability,
    val,
  });
  return {
    key: xdr.LedgerKey.contractData(
      new xdr.LedgerKeyContractData({ contract, key, durability }),
    ).toXDR("base64"),
    xdr: xdr.LedgerEntryData.contractData(data).toXDR("base64"),
  };
}
