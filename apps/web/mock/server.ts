/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access, @typescript-eslint/no-unsafe-return -- a stand-in handles loose JSON and XDR */
// A stand-in for the API, Stellar RPC and Horizon, serving the mock build of the
// site under the content security policy the real server has to send. Test only.
//
//   bun run mock        build and serve on http://localhost:8788
import { Keypair, StrKey, xdr } from "@stellar/stellar-sdk";
import { toBase58 as base58 } from "@thruputchain/client";

import { ledgerEntry } from "../../../packages/sdk/test/mock.ts";
import {
  advance,
  assets,
  BTC,
  create,
  type Faults,
  gatewayEntry,
  ISSUER,
  type Json,
  noFaults,
  quote,
  reserves,
  ROUTES,
  routes,
  seed,
  status,
  USER,
} from "./data.ts";
import {
  burn,
  BURN_NUMBER,
  lock,
  node,
  overview,
  THRUPUT,
  type ThruputFaults,
  thruputFaults,
} from "./thruput.ts";

export const CSP =
  "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'";

// The XDR types of the Stellar SDK are stricter than what a stand-in needs.
const X = xdr as any;

const DIST = new URL("../dist-mock", import.meta.url).pathname;

let faults: Faults = noFaults();
let thruput: ThruputFaults = thruputFaults();
const byKey = new Map<string, Json>();
const byId = new Map<string, Json>();
let lastSent = "";

const json = (
  value: unknown,
  code = 200,
  headers: Record<string, string> = {},
) => Response.json(value, { status: code, headers });
const problem = (
  code: number,
  name: string,
  detail: string,
  headers: Record<string, string> = {},
) =>
  json(
    {
      type: "about:blank",
      title: name,
      status: code,
      code: name,
      detail,
      request_id: "req_mock",
    },
    code,
    headers,
  );
const strip = ({ history: _, ...t }: Json) => t;

function accountEntry(address: string): string {
  return X.LedgerEntryData.account(
    new X.AccountEntry({
      accountId: Keypair.fromPublicKey(address).xdrAccountId(),
      balance: X.Int64.fromString("100000000000"),
      seqNum: X.Int64.fromString("7"),
      numSubEntries: 0,
      inflationDest: null,
      flags: 0,
      homeDomain: "",
      thresholds: Buffer.from([1, 0, 0, 0]),
      signers: [],
      ext: X.AccountEntryExt.v0(),
    }),
  ).toXDR("base64");
}

async function rpc(request: Request): Promise<Response> {
  const { id, method, params } = (await request.json()) as {
    id: number;
    method: string;
    params: any;
  };
  const reply = (result: unknown) => json({ jsonrpc: "2.0", id, result });
  if (method === "getLedgerEntries") {
    const key = (params.keys as string[])[0]!;
    const wanted = X.LedgerKey.fromXDR(key, "base64");
    if (wanted.type === "account") {
      const owner = StrKey.encodeEd25519PublicKey(
        wanted.account.accountId.ed25519.value,
      );
      return reply({
        entries: [{ key, xdr: accountEntry(owner), lastModifiedLedgerSeq: 1 }],
        latestLedger: 2,
      });
    }
    const known =
      ROUTES.map((r) => gatewayEntry(r, faults)).find((e) => e.key === key) ??
      ledgerEntry();
    return reply({
      entries:
        key === known.key ? [{ ...known, lastModifiedLedgerSeq: 1 }] : [],
      latestLedger: 2,
    });
  }
  if (method === "simulateTransaction") {
    if (thruput.tooMuch)
      return reply({
        error: "HostError: Error(Contract, #514)",
        latestLedger: 2,
        events: [],
      });
    if (faults.simulate)
      return reply({
        error: "HostError: Error(Contract, #1)",
        latestLedger: 2,
        events: [],
      });
    const data = new X.SorobanTransactionData({
      ext: X.SorobanTransactionDataExt.v0(),
      resources: new X.SorobanResources({
        footprint: new X.LedgerFootprint({ readOnly: [], readWrite: [] }),
        instructions: 0,
        diskReadBytes: 0,
        writeBytes: 0,
      }),
      resourceFee: X.Int64.fromString("100"),
    });
    return reply({
      transactionData: data.toXDR("base64"),
      minResourceFee: "100",
      results: [{ auth: [], xdr: X.ScVal.scvVoid().toXDR("base64") }],
      events: [],
      latestLedger: 2,
    });
  }
  if (method === "sendTransaction") {
    lastSent = params.transaction as string;
    return reply({
      status: faults.busy ? "TRY_AGAIN_LATER" : "PENDING",
      hash: "cd".repeat(32),
      latestLedger: 2,
      latestLedgerCloseTime: "1",
    });
  }
  if (method === "getTransaction") {
    const seconds = Math.floor(Date.now() / 1000);
    if (faults.lost)
      return reply({
        status: "NOT_FOUND",
        txHash: params.hash,
        latestLedger: 3,
        latestLedgerCloseTime: String(
          faults.lost === "expired" ? seconds + 3600 : seconds,
        ),
        oldestLedger: 1,
        oldestLedgerCloseTime: "1",
      });
    const body = faults.fail
      ? X.TransactionResultResult.txFailed([])
      : X.TransactionResultResult.txSuccess([]);
    const result = new X.TransactionResult({
      feeCharged: X.Int64.fromString("100"),
      result: body,
      ext: X.TransactionResultExt.v0(),
    });
    const meta = X.TransactionMeta.v3(
      new X.TransactionMetaV3({
        ext: X.ExtensionPoint.v0(),
        txChangesBefore: [],
        operations: [],
        txChangesAfter: [],
        sorobanMeta: null,
      }),
    );
    return reply({
      status: faults.fail ? "FAILED" : "SUCCESS",
      txHash: "cd".repeat(32),
      latestLedger: 3,
      latestLedgerCloseTime: "2",
      oldestLedger: 1,
      oldestLedgerCloseTime: "1",
      ledger: 3,
      createdAt: "2",
      applicationOrder: 1,
      feeBump: false,
      envelopeXdr: lastSent,
      resultXdr: result.toXDR("base64"),
      resultMetaXdr: meta.toXDR("base64"),
    });
  }
  return json({ jsonrpc: "2.0", id, error: { code: -32601, message: method } });
}

async function api(request: Request, url: URL): Promise<Response> {
  const path = url.pathname;
  const route = `${request.method} ${path}`;
  if (faults.down.some((p) => path.startsWith(p)))
    return problem(
      503,
      "chain_unavailable",
      "A chain cannot be read right now.",
    );
  if (path.startsWith("/v1/thruput")) return thruputApi(path);
  if (route === "GET /v1/status") return json(status(faults));
  if (route === "GET /v1/assets") return json({ data: assets(faults) });
  if (route === "GET /v1/routes") {
    const wanted = url.searchParams.get("direction");
    const asset = url.searchParams.get("asset");
    return json({
      data: routes(faults).filter(
        (r) =>
          (!wanted || r.direction === wanted) && (!asset || r.asset === asset),
      ),
    });
  }
  if (route === "GET /v1/reserves") return json({ data: reserves(faults) });
  if (route === "POST /v1/quotes")
    return json(quote((await request.json()) as Json));
  if (route === "POST /v1/transfers") {
    const key = request.headers.get("idempotency-key") ?? crypto.randomUUID();
    const known = byKey.get(key);
    if (known) return json(strip(known));
    if (faults.create === "amount_above_maximum")
      return problem(
        422,
        "amount_above_maximum",
        faults.lure || "Less than this can move right now.",
      );
    if (faults.create === "rate_limited")
      return problem(429, "rate_limited", "Too many requests. Wait an hour.", {
        "retry-after": "3600",
      });
    if (faults.create === "unavailable")
      return problem(
        503,
        "chain_unavailable",
        "Stellar cannot be read right now.",
        { "retry-after": "60" },
      );
    const made = await create((await request.json()) as Json, faults);
    byKey.set(key, made);
    byId.set(made.id, made);
    return json(strip(made), 201);
  }
  if (route === "GET /v1/transfers") {
    const address = url.searchParams.get("address");
    const limit = Number(url.searchParams.get("limit") ?? 20);
    // A transfer is listed only once something has arrived for it.
    const all = [...byId.values()]
      .filter((t) => t.source_transaction)
      .filter(
        (t) =>
          !address ||
          [t.sender, t.recipient, t.refund_address].includes(address),
      )
      .reverse();
    const from = Number(url.searchParams.get("cursor") ?? 0);
    return json({
      data: (faults.empty ? [] : all.slice(from, from + limit)).map(strip),
      next_cursor: from + limit < all.length ? String(from + limit) : null,
    });
  }
  const one = /^\/v1\/transfers\/(\w+)$/.exec(path);
  if (one) {
    const found = byId.get(one[1]!);
    return found
      ? json(found)
      : problem(404, "transfer_not_found", "No transfer has this id.");
  }
  const lookup = /^\/v1\/transactions\/([^/]+)\/([0-9a-f]{64})$/.exec(path);
  if (lookup) {
    const chain = decodeURIComponent(lookup[1]!);
    const list = [...byId.values()]
      .filter((t) =>
        [t.source_transaction, t.destination_transaction].some(
          (x) => x?.chain === chain && x.hash === lookup[2],
        ),
      )
      .map(strip);
    return json({
      chain,
      hash: lookup[2],
      result: list.length ? "tracked" : "not_seen",
      transfers: list,
      chain_height:
        chain === BTC
          ? 231906
          : chain === "stellar:testnet"
            ? 4181963
            : 7412880,
      checked_at: new Date().toISOString(),
    });
  }
  return problem(404, "route_not_found", "The mock does not have this path.");
}

const THRUPUT_NETWORK = base58(Buffer.from(THRUPUT.network, "hex"));
const THRUPUT_USER = THRUPUT.client_address;

function thruputApi(path: string): Response {
  const absent = () =>
    problem(404, "route_not_found", "This server does not serve Thruput.");
  if (thruput.absent) return absent();
  if (path === "/v1/thruput") return json(overview(thruput));
  const locked = /^\/v1\/thruput\/locks\/([0-9a-f]{64})$/.exec(path);
  if (locked && thruput.lock !== "unknown")
    return json(lock(locked[1]!, thruput, USER, THRUPUT_USER));
  const burned = /^\/v1\/thruput\/burns\/(\d+)$/.exec(path);
  if (burned && thruput.burn !== "unknown")
    return json(
      burn(Number(burned[1] ?? BURN_NUMBER), thruput, THRUPUT_USER, USER),
    );
  return absent();
}

/** Lets a test arrange what comes next. */
async function control(request: Request, path: string): Promise<Response> {
  const body = (await request.json().catch(() => ({}))) as Json;
  if (path === "/__mock/seed") {
    for (const t of await seed()) byId.set(t.id, t);
  } else if (path === "/__mock/reset") {
    faults = noFaults();
    thruput = thruputFaults();
    byKey.clear();
    byId.clear();
    lastSent = "";
  } else if (path === "/__mock/faults") {
    Object.assign(faults, body);
  } else if (path === "/__mock/thruput") {
    Object.assign(thruput, body);
  } else if (path === "/__mock/advance") {
    const t = byId.get(body.id);
    if (!t) return json({}, 404);
    advance(t, body.change, body.detail ?? body.change.status);
  }
  return json({ sent: lastSent });
}

async function file(path: string): Promise<Response> {
  const name = path.endsWith("/") ? `${path}index.html` : path;
  const found = Bun.file(DIST + name);
  if (!name.includes("..") && (await found.exists()))
    return new Response(found);
  return new Response(Bun.file(`${DIST}/404.html`), { status: 404 });
}

export function start(port = 8788) {
  return Bun.serve({
    hostname: "localhost",
    port,
    async fetch(request) {
      const url = new URL(request.url);
      const path = url.pathname;
      const response = path.startsWith("/__mock/")
        ? await control(request, path)
        : path.startsWith("/v1/")
          ? await api(request, url)
          : path === "/rpc"
            ? await rpc(request)
            : path === "/thruput-rpc"
              ? await node(request, thruput, THRUPUT_NETWORK)
              : path.startsWith("/horizon/accounts/")
                ? horizon()
                : await file(path);
      response.headers.set("content-security-policy", CSP);
      return response;
    },
  });
}

function horizon(): Response {
  if (faults.down.some((p) => p === "/horizon")) return json({}, 500);
  if (faults.account === "missing") return json({ status: 404 }, 404);
  const lines = ["tkBTC", ...ROUTES.map((r) => `tk${r.symbol}`)].map(
    (code) => ({
      asset_code: code,
      asset_issuer: ISSUER,
      balance: code === "tkSTRK" ? "1200.0000000" : "0.2497500",
    }),
  );
  return json({
    balances: [
      { asset_type: "native", balance: "100.0000000" },
      ...(faults.account === "ready" ? lines : []),
    ],
  });
}

if (import.meta.main) {
  const { url } = start(Number(process.argv[2] ?? 8788));
  // `bun mock/server.ts 8788 seed` starts with a transfer of every asset in every state.
  if (process.argv[3] === "seed")
    await fetch(new URL("/__mock/seed", url), { method: "POST" });
  console.log(`mock site and API on ${url}`);
}
