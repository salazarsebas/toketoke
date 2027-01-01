/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access -- a stand-in handles loose JSON */
// Stand-in for the API and for a Stellar RPC, for tests. Everything it reports is invented.
// Requests and answers are checked against docs/api/openapi.yaml, so it cannot drift from it.
// An Idempotency-Key such as "swap-address:1" makes it misbehave.
//
// usage: node test/mock.ts [port]
import { readFileSync } from "node:fs";
import {
  createServer,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";

import { Address, xdr } from "@stellar/stellar-sdk";
import formats from "ajv-formats";
import { Ajv2020 } from "ajv/dist/2020.js";
import { parse } from "yaml";

import { chains } from "../src/chains.ts";
import { depositAddress } from "../src/deposit.ts";
import { transferSalt, withdrawalRequest } from "../src/withdrawal.ts";
import { ATTACKER, BRIDGE, VAULT } from "./fixtures.ts";

const spec = parse(
  readFileSync(
    new URL("../../../docs/api/openapi.yaml", import.meta.url),
    "utf8",
  ),
);
const ajv = new Ajv2020({ strict: false, allErrors: true });
(formats as unknown as (a: Ajv2020) => void)(ajv);
ajv.addSchema({ $id: "api", components: spec.components });

/** Loose on purpose: the schema check is what holds the mock to the contract. */
type Json = Record<string, any>;

function valid(schema: string, value: unknown): void {
  const validate = ajv.getSchema(`api#/components/schemas/${schema}`)!;
  if (!validate(value))
    throw new Refusal(
      500,
      "internal",
      `${schema}: ${ajv.errorsText(validate.errors)}`,
    );
}

class Refusal extends Error {
  readonly status: number;
  readonly code: string;
  readonly retryAfter: number | undefined;
  constructor(
    status: number,
    code: string,
    detail: string,
    retryAfter?: number,
  ) {
    super(detail);
    this.status = status;
    this.code = code;
    this.retryAfter = retryAfter;
  }
}

// The bridge's instance storage, encoded by the Stellar SDK.
const symbol = (name: string) => xdr.ScVal.scvSymbol(name);
const u32 = (n: number) => xdr.ScVal.scvU32(n);
const entry = (key: xdr.ScVal, val: xdr.ScVal) =>
  new xdr.ScMapEntry({ key, val });
const struct = (fields: Json) =>
  xdr.ScVal.scvMap(
    Object.keys(fields)
      .sort()
      .map((name) => entry(symbol(name), fields[name])),
  );
const bytes = (keys: string[]) =>
  xdr.ScVal.scvBytes(Buffer.from(keys.join(""), "hex"));

export function ledgerEntry(minimum: bigint = VAULT.minimum): {
  key: string;
  xdr: string;
} {
  const contract = new Address(BRIDGE).toScAddress();
  const key = xdr.ScVal.scvLedgerKeyContractInstance();
  const durability = xdr.ContractDataDurability.persistent;
  const vault = struct({
    keys: struct({
      quorum: u32(VAULT.operators.threshold),
      operators: bytes(VAULT.operators.keys),
      cosign: u32(VAULT.cosigners.threshold),
      cosigners: bytes(VAULT.cosigners.keys),
    }),
  });
  const storage = [
    entry(
      xdr.ScVal.scvVec([symbol("Config")]),
      struct({
        min_amount: xdr.ScVal.scvI64(xdr.Int64.fromString(String(minimum))),
        refund_after: u32(VAULT.refundAfter),
      }),
    ),
    entry(xdr.ScVal.scvVec([symbol("Version")]), u32(VAULT.version)),
    entry(xdr.ScVal.scvVec([symbol("Vault"), u32(VAULT.version)]), vault),
  ];
  const val = xdr.ScVal.scvContractInstance(
    new xdr.ScContractInstance({
      executable: xdr.ContractExecutable.contractExecutableStellarAsset(),
      storage,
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

const STEP = 60;
const FEE = 500n;
/** Bitcoin counts in satoshis. tkBTC has 7 decimals, so its unit is ten of them. */
const stellar = (chain: string) => chain === chains.stellarTestnet;
const amount = (chain: string, sats: bigint) =>
  stellar(chain)
    ? { units: String(sats / 10n), decimals: 7 }
    : { units: String(sats), decimals: 8 };
const inSats = ({ units, decimals }: Json) =>
  BigInt(units) * 10n ** BigInt(8 - decimals);
const now = () => new Date().toISOString();

let counter = 0;
const byKey = new Map<string, { body: string; transfer: Json }>();
const byId = new Map<string, Json>();
const attempts = new Map<string, number>();

function advance(
  t: Json,
  status: string,
  step: string | null,
  change: Json = {},
): void {
  Object.assign(t, {
    reason: null,
    next_action: null,
    ...change,
    status,
    step,
  });
  t.final = status === "completed";
  t.version += 1;
  t.updated_at = now();
  t.history.push({
    version: t.version,
    status,
    step,
    reason: t.reason,
    transaction: null,
    detail: status,
    at: t.updated_at,
  });
}

function play(t: Json, fault: string): void {
  const chainTransaction = (chain: string) => ({
    chain,
    hash: "ab".repeat(32),
    index: 0,
    confirmations: 3,
    required_confirmations: 3,
    url: null,
  });
  const sats =
    t.amounts.expected.decimals === 7
      ? BigInt(t.amounts.expected.units) * 10n
      : BigInt(t.amounts.expected.units);
  const sent = amount(t.source_chain, sats + FEE);
  const steps: (() => void)[] = [
    () =>
      advance(t, "confirming", "seen", {
        amounts: { ...t.amounts, sent },
        source_transaction: chainTransaction(t.source_chain),
      }),
    () =>
      fault === "trustline"
        ? advance(t, "action_required", null, {
            reason: "trustline_missing",
            next_action: {
              type: "add_trustline",
              chain: t.destination_chain,
              account: t.recipient,
              asset: `tkBTC:${ATTACKER.account}`,
            },
          })
        : advance(t, "authorizing", "attesting"),
    () =>
      advance(t, "completed", null, {
        amounts: { ...t.amounts, received: t.amounts.expected },
        destination_transaction: chainTransaction(t.destination_chain),
      }),
  ];
  if (fault === "trustline") steps.pop();
  steps.forEach((run, i) => setTimeout(run, STEP * (i + 1)).unref());
}

async function create(
  key: string,
  body: string,
): Promise<{ status: number; transfer: Json }> {
  const request = JSON.parse(body) as Json;
  valid("TransferRequest", request);
  const known = byKey.get(key);
  if (known) {
    if (known.body !== body)
      throw new Refusal(
        422,
        "idempotency_key_reused",
        "This key was used with another request.",
      );
    return { status: 200, transfer: known.transfer };
  }
  const deposit = stellar(request.destination_chain);
  if (request.amount.decimals !== (deposit ? 8 : 7))
    throw new Refusal(422, "decimals_mismatch", "Wrong decimals.");
  const sats = inSats(request.amount);
  if (sats < 5000n)
    throw new Refusal(422, "amount_below_minimum", "The minimum is 5000 sats.");
  const fault = key.includes(":") ? key.split(":")[0]! : "";
  const id = `tr_${(++counter).toString(36).padStart(26, "0")}`;
  let next: Json;
  if (deposit) {
    const salt = counter;
    const terms = {
      bridge: fault === "swap-bridge" ? ATTACKER.contract : BRIDGE,
      recipient:
        fault === "swap-recipient" ? ATTACKER.account : request.recipient,
      refundAddress: request.refund_address,
      salt,
    };
    const vault =
      fault === "swap-keys"
        ? { ...VAULT, operators: { threshold: 1, keys: [ATTACKER.key] } }
        : VAULT;
    const own = await depositAddress(terms, vault);
    next = {
      type: "send_to_address",
      amount:
        fault === "evil-deposit-amount"
          ? amount(request.source_chain, 10n * sats)
          : request.amount,
      deposit_address: {
        address: own.address,
        recipient: request.recipient,
        refund_address: request.refund_address,
        minimum: amount(request.source_chain, 5000n),
        derivation: {
          type: "bitcoin_p2wsh",
          version: fault === "old-version" ? 0 : VAULT.version,
          salt,
        },
      },
    };
  } else {
    const units =
      BigInt(request.amount.units) * (fault === "evil-amount" ? 100n : 1n);
    const terms = {
      bridge: BRIDGE,
      owner: request.sender,
      units,
      recipient: request.recipient,
    };
    const call = await withdrawalRequest({
      ...terms,
      salt: await transferSalt(id),
    });
    next = {
      type: "invoke_stellar_contract",
      chain: request.source_chain,
      contract: fault === "evil-contract" ? ATTACKER.contract : call.contract,
      function: fault === "evil-function" ? "cancel" : call.function,
      arguments: call.arguments,
    };
  }
  const at = now();
  const transfer: Json = {
    id,
    version: 1,
    direction: deposit ? "deposit" : "withdrawal",
    asset: request.asset,
    source_chain: request.source_chain,
    destination_chain: request.destination_chain,
    status: "awaiting_funds",
    step: null,
    final: false,
    reason: null,
    amounts: {
      sent: null,
      fee: amount(request.destination_chain, FEE),
      expected: amount(request.destination_chain, sats - FEE),
      received: null,
    },
    sender: request.sender ?? null,
    recipient: request.recipient,
    refund_address: request.refund_address ?? null,
    refund: null,
    next_action: next,
    source_transaction: null,
    destination_transaction: null,
    refund_transaction: null,
    message_id: null,
    estimated_completion_at: null,
    expires_at: null,
    created_at: at,
    updated_at: at,
    history: [
      {
        version: 1,
        status: "awaiting_funds",
        step: null,
        reason: null,
        transaction: null,
        detail: "Created.",
        at,
      },
    ],
  };
  byKey.set(key, { body, transfer });
  byId.set(id, transfer);
  play(transfer, fault);
  return { status: 201, transfer };
}

const withoutHistory = ({ history: _, ...transfer }: Json) => transfer;
const sats = (n: number) => ({ units: String(n), decimals: 8 });
const BTC = chains.bitcoinSignet;
const XLM = chains.stellarTestnet;

function network(): Json {
  const direction = (name: string) => ({
    asset: "btc",
    direction: name,
    status: "open",
    since: null,
    stopped_by: null,
    until: null,
    reason: null,
    available: sats(300_000_000),
    maximum: sats(300_000_000),
    total_remaining: name === "deposit" ? sats(10_000_000_000) : null,
  });
  const chain = (id: string, name: string) => ({
    chain: id,
    name,
    status: "operational",
    height: 1,
    block_time: now(),
    observed_at: now(),
  });
  return {
    status: "operational",
    checked_at: now(),
    contracts: {
      bridge: BRIDGE,
      bitcoin_client: BRIDGE,
      guardian_registry: BRIDGE,
      issuer: BRIDGE,
      token: BRIDGE,
    },
    vaults: [],
    directions: [direction("deposit"), direction("withdrawal")],
    chains: [chain(BTC, "Bitcoin signet"), chain(XLM, "Stellar testnet")],
    guardians: {
      set: 1,
      vault_version: 1,
      members: [
        {
          role: "operator",
          account: ATTACKER.account,
          last_signed_at: null,
          last_signed_url: null,
        },
      ],
    },
  };
}

async function answer(
  req: IncomingMessage,
  res: ServerResponse,
  body: string,
): Promise<void> {
  const url = new URL(req.url ?? "/", "http://mock");
  const route = `${req.method} ${url.pathname}`;
  const send = (status: number, value: unknown, schema?: string): void => {
    if (schema) valid(schema, value);
    res.writeHead(status, { "content-type": "application/json" });
    res.end(JSON.stringify(value));
  };
  const list = (values: Json[], schema: string) => {
    values.forEach((value) => valid(schema, value));
    send(200, { data: values });
  };

  // A bridge whose smallest deposit is above what the cases send.
  if (route === "POST /high-minimum-rpc") {
    return send(200, {
      jsonrpc: "2.0",
      id: 1,
      result: { entries: [ledgerEntry(1_000_000n)], latestLedger: 1 },
    });
  }
  if (route === "POST /rpc" || route === "POST /other-rpc") {
    const { params } = JSON.parse(body) as { params: { keys: string[] } };
    const known = ledgerEntry();
    const entries =
      params.keys.includes(known.key) && route === "POST /rpc" ? [known] : [];
    return send(200, {
      jsonrpc: "2.0",
      id: 1,
      result: { entries, latestLedger: 1 },
    });
  }
  if (route === "GET /v1/status") return send(200, network(), "NetworkStatus");
  if (route === "GET /v1/assets") {
    const native = {
      chain: BTC,
      chain_name: "Bitcoin signet",
      kind: "native",
      reference: null,
      decimals: 8,
    };
    return list(
      [{ id: "btc", symbol: "BTC", name: "Bitcoin", deployments: [native] }],
      "Asset",
    );
  }
  if (route === "GET /v1/routes") {
    const routes = (["deposit", "withdrawal"] as const).map((direction) => {
      const [from, to] = direction === "deposit" ? [BTC, XLM] : [XLM, BTC];
      return {
        asset: "btc",
        direction,
        source_chain: from,
        destination_chain: to,
        status: "open",
        reason: null,
        minimum: amount(from, direction === "deposit" ? 5000n : 5500n),
        maximum: amount(from, 300_000_000n),
        available: amount(from, 300_000_000n),
        fee: { basis_points: 10, minimum: amount(to, FEE) },
        source_confirmations: direction === "deposit" ? 3 : 1,
        destination_confirmations: direction === "deposit" ? 1 : 3,
        estimated_seconds: 1800,
      };
    });
    const wanted = url.searchParams.get("direction");
    return list(
      routes.filter((r) => !wanted || r.direction === wanted),
      "Route",
    );
  }
  if (route === "GET /v1/reserves") {
    const seen = { height: 1, observed_at: now() };
    const reserve = {
      asset: "btc",
      external_chain: BTC,
      status: "covered",
      locked: { amount: sats(100), ...seen, addresses: [] },
      issued: {
        amount: { units: "10", decimals: 7 },
        ...seen,
        contract: BRIDGE,
      },
      in_transit: { deposits: sats(0), withdrawals: sats(0) },
    };
    return list([reserve], "Reserve");
  }
  if (route === "POST /v1/quotes") {
    const request = JSON.parse(body) as Json;
    valid("QuoteRequest", request);
    const total = inSats(request.amount);
    const fee = total / 1000n > FEE ? total / 1000n : FEE;
    return send(
      200,
      {
        asset: request.asset,
        direction: stellar(request.destination_chain)
          ? "deposit"
          : "withdrawal",
        send: request.amount,
        fee: amount(request.destination_chain, fee),
        receive: amount(request.destination_chain, total - fee),
        estimated_seconds: 1800,
      },
      "Quote",
    );
  }
  if (route === "POST /v1/transfers") {
    const key = String(req.headers["idempotency-key"] ?? crypto.randomUUID());
    const attempt = (attempts.get(key) ?? 0) + 1;
    attempts.set(key, attempt);
    if (key.startsWith("flaky:") && attempt < 3)
      throw new Refusal(503, "chain_unavailable", "Try again.", 0);
    if (key.startsWith("limited:"))
      throw new Refusal(429, "rate_limited", "Slow down.", 3600);
    const { status, transfer } = await create(key, body);
    if (key.startsWith("lost:") && attempt === 1) return void res.destroy(); // Created, but the answer never arrives.
    return send(status, withoutHistory(transfer), "Transfer");
  }
  if (route === "GET /v1/transfers") {
    const address = url.searchParams.get("address");
    const limit = Number(url.searchParams.get("limit") ?? 20);
    // A transfer is listed only once something has arrived for it.
    const all = [...byId.values()]
      .filter((t) => t.source_transaction)
      .filter((t) => !address || [t.sender, t.recipient].includes(address))
      .reverse();
    const from = Number(url.searchParams.get("cursor") ?? 0);
    const next = from + limit < all.length ? String(from + limit) : null;
    return send(
      200,
      {
        data: all.slice(from, from + limit).map(withoutHistory),
        next_cursor: next,
      },
      "TransferPage",
    );
  }
  const single = /^GET \/v1\/transfers\/(\w+)$/.exec(route);
  if (single) {
    const transfer = byId.get(single[1]!);
    if (!transfer)
      throw new Refusal(404, "transfer_not_found", "No transfer has this id.");
    // Answers at once, which the contract allows.
    return send(200, transfer, "TransferDetail");
  }
  const lookup = /^GET \/v1\/transactions\/([^/]+)\/([0-9a-f]{64})$/.exec(
    route,
  );
  if (lookup) {
    const transfers = [...byId.values()]
      .filter((t) => t.source_transaction?.hash === lookup[2])
      .map(withoutHistory);
    const found = {
      chain: decodeURIComponent(lookup[1]!),
      hash: lookup[2]!,
      result: transfers.length ? "tracked" : "not_seen",
      transfers,
      chain_height: 1,
      checked_at: now(),
    };
    return send(200, found, "TransactionLookup");
  }
  throw new Refusal(404, "not_found", "The mock does not have this path.");
}

export function start(port = 0): Promise<{ url: string; stop: () => void }> {
  const server = createServer((req, res) => {
    res.setHeader("access-control-allow-origin", "*");
    res.setHeader("access-control-expose-headers", "Retry-After");
    if (req.method === "OPTIONS") {
      res.writeHead(204, {
        "access-control-allow-methods": "GET, POST",
        "access-control-allow-headers": "content-type, idempotency-key",
      });
      return void res.end();
    }
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => {
      answer(req, res, body).catch((error: unknown) => {
        const refusal =
          error instanceof Refusal
            ? error
            : new Refusal(500, "internal", String(error));
        if (refusal.status === 500) console.error(refusal.message);
        const { status, code, retryAfter, message } = refusal;
        const problem = {
          type: "about:blank",
          title: code,
          status,
          code,
          detail: message,
          request_id: "req_mock",
        };
        valid("Problem", problem);
        res.writeHead(status, {
          "content-type": "application/problem+json",
          ...(retryAfter !== undefined && {
            "retry-after": String(retryAfter),
          }),
        });
        res.end(JSON.stringify(problem));
      });
    });
  });
  return new Promise((resolve) => {
    server.listen(port, "127.0.0.1", () => {
      const address = server.address() as { port: number };
      resolve({
        url: `http://127.0.0.1:${address.port}`,
        stop: () => {
          server.closeAllConnections();
          server.close();
        },
      });
    });
  });
}

if (import.meta.main) {
  const { url } = await start(Number(process.argv[2] ?? 8080));
  console.log(`mock API and RPC on ${url}, bridge ${BRIDGE}`);
}
