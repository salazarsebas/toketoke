// Reads the bridge contract directly, through RPC endpoints the integrator chooses.
import { toHex } from "./bytes.ts";
import type { KeyGroup, Vault } from "./deposit.ts";
import { ConnectionError, VerificationError } from "./errors.ts";
import { sleep } from "./sleep.ts";
import { contractDataKey, decodeContractData, type Value } from "./xdr.ts";

/** What we need of `fetch`. Narrower than `typeof fetch`, which runtimes extend in their own ways. */
export type Fetch = (
  url: string | URL,
  init?: RequestInit,
) => Promise<Response>;

export interface RpcOptions {
  /** With several endpoints, all of them have to give the same answer. */
  rpc: string | string[];
  fetch?: Fetch;
  signal?: AbortSignal;
}

/** Two providers can be a ledger apart. */
const LEDGER_TRIES = 4;
const LEDGER_WAIT = 2000;

async function readFrom(
  url: string,
  key: string,
  options: RpcOptions,
): Promise<string | null> {
  let body: {
    result?: { entries?: { xdr: string }[] | null };
    error?: { message: string };
  } | null;
  try {
    const response = await (options.fetch ?? fetch)(url, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "getLedgerEntries",
        params: { keys: [key] },
      }),
      ...(options.signal && { signal: options.signal }),
    });
    body = (await response.json()) as typeof body;
  } catch (cause) {
    options.signal?.throwIfAborted();
    throw new ConnectionError(`Stellar RPC ${url} did not answer`, { cause });
  }
  if (!body?.result)
    throw new ConnectionError(
      `Stellar RPC ${url}: ${body?.error?.message ?? "no result"}`,
    );
  return body.result.entries?.[0]?.xdr ?? null;
}

function unreadable(cause?: unknown): VerificationError {
  const message =
    "The RPC answered with another entry, or with one this version of the package cannot read.";
  return new VerificationError("unsupported", message, { cause });
}

/** The contract's instance storage. */
async function instance(
  contract: string,
  options: RpcOptions,
  kind: "bridge" | "gateway",
): Promise<Map<string, Value>> {
  const ledgerKey = contractDataKey(contract);
  const urls = [options.rpc].flat();
  if (!urls.length) throw new RangeError("no RPC endpoint configured");
  for (let attempt = 1; ; attempt++) {
    const [first = null, ...others] = await Promise.all(
      urls.map((url) => readFrom(url, ledgerKey, options)),
    );
    if (others.every((other) => other === first)) {
      let stored: Value | null = null;
      try {
        if (first !== null) stored = decodeContractData(first, ledgerKey);
      } catch (cause) {
        throw unreadable(cause);
      }
      if (stored instanceof Map) return stored;
      throw new VerificationError(
        `${kind}_not_found`,
        `${contract} is not a ${kind} on this network.`,
      );
    }
    if (attempt === LEDGER_TRIES) {
      throw new VerificationError(
        "rpc_disagreement",
        "The Stellar RPC endpoints gave different answers.",
      );
    }
    await sleep(LEDGER_WAIT, options.signal);
  }
}

function field(value: Value | undefined, name: string): Value | undefined {
  return value instanceof Map ? value.get(name) : undefined;
}

function group(keys: Value | undefined, need: Value | undefined): KeyGroup {
  if (
    !(keys instanceof Uint8Array) ||
    keys.length % 33 ||
    typeof need !== "number"
  )
    throw unreadable();
  return { threshold: need, keys: toHex(keys).match(/.{66}/g) ?? [] };
}

/** The vault as the bridge contract has it. */
export type BridgeVault = Vault & {
  version: number;
  /** Smallest deposit in satoshis that the contract credits. */
  minimum: bigint;
};

/** The keys that the current version of the vault has, which decide every new deposit address. */
export async function readVault(
  bridge: string,
  options: RpcOptions,
): Promise<BridgeVault> {
  const storage = await instance(bridge, options, "bridge");
  const version = storage.get('["Version"]');
  if (typeof version !== "number")
    throw new VerificationError(
      "bridge_not_found",
      `${bridge} is not a bridge.`,
    );
  const keys = field(storage.get(JSON.stringify(["Vault", version])), "keys");
  const config = storage.get('["Config"]');
  const refundAfter = field(config, "refund_after");
  const minimum = field(config, "min_amount");
  if (typeof refundAfter !== "number" || typeof minimum !== "bigint")
    throw unreadable();
  return {
    version,
    operators: group(field(keys, "operators"), field(keys, "quorum")),
    cosigners: group(field(keys, "cosigners"), field(keys, "cosign")),
    refundAfter,
    minimum,
  };
}

/** What the gateway contract of a vault was made with. */
export interface Gateway {
  /** Id of the vault's network, the vault, and the asset they hold, 32 bytes each as hex. */
  network: string;
  vault: string;
  asset: string;
  token: string;
}

export async function readGateway(
  gateway: string,
  options: RpcOptions,
): Promise<Gateway> {
  const config = (await instance(gateway, options, "gateway")).get(
    '["Config"]',
  );
  const word = (name: string): string => {
    const value = field(config, name);
    if (!(value instanceof Uint8Array) || value.length !== 32)
      throw unreadable();
    return toHex(value);
  };
  const token = field(config, "token");
  if (typeof token !== "string") throw unreadable();
  return {
    network: word("network"),
    vault: word("vault"),
    asset: word("asset"),
    token,
  };
}
