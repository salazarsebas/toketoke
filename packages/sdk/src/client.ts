import { type BridgeVault, type Fetch, readVault } from "./bridge.ts";
import { type BitcoinNetwork, chains } from "./chains.ts";
import { depositAddress, type DepositAddressResult } from "./deposit.ts";
import { ApiError, ConnectionError, VerificationError } from "./errors.ts";
import { sleep } from "./sleep.ts";
import type {
  Amount,
  Asset,
  Direction,
  NetworkStatus,
  NextAction,
  Problem,
  Quote,
  QuoteRequest,
  Reserve,
  Route,
  TransactionLookup as WireLookup,
  Transfer as WireTransfer,
  TransferDetail as WireDetail,
  TransferPage as WirePage,
  TransferRequest,
} from "./types.ts";
import type { PinnedRoute, RefundCall } from "./vaults.ts";
import {
  type ContractCall,
  transferSalt,
  withdrawalRequest,
} from "./withdrawal.ts";

export interface Options {
  /** Origin of the API. */
  baseUrl: string;
  /**
   * The bridge contract. Take it from the documentation, never from the API. Needed to
   * create transfers of bitcoin.
   */
  bridge?: string;
  /**
   * The routes of the other assets: `routes` of the deployment file, from the documentation,
   * never from the API.
   */
  routes?: PinnedRoute[];
  /** Of the Stellar network that the gateways of `routes` are on. Default: testnet. */
  passphrase?: string;
  /**
   * The Bitcoin chain of this bridge. Default `signet`. A client refuses addresses of the
   * other one.
   */
  bitcoinNetwork?: BitcoinNetwork;
  /**
   * Stellar RPC endpoints you choose. The vault's keys are read here, straight from the
   * contracts. Needed to create deposits, unless they are bitcoin and you pin `vault`.
   */
  rpc?: string | string[];
  /** Pin the vault yourself instead of reading it. You then follow key changes by hand. */
  vault?: BridgeVault;
  /** Milliseconds before a request without an answer counts as failed. Default 15000. */
  timeout?: number;
  fetch?: Fetch;
}

/**
 * What the user still has to do. A deposit address or a contract call is left out here on
 * purpose: `createTransfer` hands them over once they are checked.
 */
export type PendingAction =
  | Extract<NextAction, { type: "add_trustline" | "claim_refund" }>
  | { type: "send_to_address" | "invoke_stellar_contract" };

type Safe<T extends WireTransfer> = Omit<T, "next_action" | "refund"> & {
  next_action: PendingAction | null;
  /**
   * Deposit of a route: the server says that nothing was swept yet, so the refund address
   * can take the coins back with `refundCall`.
   */
  refundable: boolean;
};
export type Transfer = Safe<WireTransfer>;
export type TransferDetail = Safe<WireDetail>;
export type TransferPage = Omit<WirePage, "data"> & { data: Transfer[] };
export type TransactionLookup = Omit<WireLookup, "transfers"> & {
  transfers: Transfer[];
};

/** Computed from your own request. What the API sent had to match. */
export type Instructions =
  | ({
      type: "send_to_address";
      amount: Amount;
      /** The smallest deposit the bridge contract credits. */
      minimum: Amount;
      /** Blocks until your refund key can take back a deposit nobody has moved. */
      refundAfter: number;
      /** How many of each group's keys have to sign to move the deposit. */
      operators: { threshold: number; total: number };
      cosigners: { threshold: number; total: number };
    } & DepositAddressResult)
  | {
      /** A deposit into a vault. Any wallet of that network can send it. */
      type: "send_to_vault";
      chain: string;
      address: string;
      /** Hex. What the address stands for. */
      commit: string;
      /** In decimals, when the recipient is a customer of a shared account. */
      memo: string | null;
      amount: Amount;
      /** The smallest deposit the vault takes. */
      minimum: Amount;
      /**
       * The way back for as long as nothing was swept: `call` is for the wallet at
       * `address`, and needs no server. Keep it with the deposit address.
       */
      refund: { address: string; inner: string; call: RefundCall };
    }
  | ({ type: "invoke_stellar_contract" } & ContractCall);

export interface CreatedTransfer extends Transfer {
  /** Null when the user has nothing left to do, as when this key was used before. */
  instructions: Instructions | null;
  /**
   * What `verifyWebhook` needs, for a request with a `webhook_url`. Only the answer that
   * created the transfer has it: store it. If a retry lost it, create another transfer.
   */
  webhook_secret?: string;
}

export interface CallOptions {
  signal?: AbortSignal;
}

const ATTEMPTS = 4;
const RETRYABLE = new Set([409, 429, 500, 502, 503, 504]);
/** Longest `Retry-After` to sit through, in seconds. Past this the caller decides. */
const PATIENCE = 20;
/** Seconds the server is asked to hold a request while nothing changes. */
const HOLD = 25;
/** Pause between two looks at a transfer when the server answers at once. Grows while nothing changes. */
const FIRST_PAUSE = 2000;
const LONGEST_PAUSE = 15_000;

function backoff(attempt: number): number {
  return Math.min(250 * 2 ** attempt, 15_000) * (0.5 + Math.random() / 2);
}

/** Every `{ units, decimals }` in an answer gets a bigint. */
function amounts(_: string, value: unknown): unknown {
  const amount = value as { units?: unknown; decimals?: unknown } | null;
  return typeof amount?.units === "string" &&
    typeof amount.decimals === "number"
    ? { units: BigInt(amount.units), decimals: amount.decimals }
    : value;
}

function safe<T extends WireTransfer>(transfer: T): Safe<T> {
  const action = transfer.next_action;
  const keep =
    !action ||
    action.type === "add_trustline" ||
    action.type === "claim_refund";
  // A call that nobody checked must not reach a wallet.
  const { refund, ...rest } = transfer;
  const next_action = keep ? action : { type: action.type };
  return { ...rest, next_action, refundable: !!refund } as Safe<T>;
}

export class Toketoke {
  readonly #options: Options;

  constructor(options: Options) {
    this.#options = options;
  }

  getStatus(options?: CallOptions): Promise<NetworkStatus> {
    return this.#send("GET", "/v1/status", options);
  }

  async listAssets(options?: CallOptions): Promise<Asset[]> {
    return (await this.#send<{ data: Asset[] }>("GET", "/v1/assets", options))
      .data;
  }

  async listRoutes(
    filter: { asset?: string; direction?: Direction } = {},
    options?: CallOptions,
  ): Promise<Route[]> {
    return (
      await this.#send<{ data: Route[] }>("GET", "/v1/routes", {
        ...options,
        query: filter,
      })
    ).data;
  }

  async listReserves(options?: CallOptions): Promise<Reserve[]> {
    return (
      await this.#send<{ data: Reserve[] }>("GET", "/v1/reserves", options)
    ).data;
  }

  /** What arrives for an amount sent. */
  quote(
    { asset, source_chain, destination_chain, amount }: QuoteRequest,
    options?: CallOptions,
  ): Promise<Quote> {
    const body = { asset, source_chain, destination_chain, amount };
    return this.#send("POST", "/v1/quotes", { ...options, body });
  }

  /**
   * Creates a transfer in either direction and returns checked instructions for the user.
   * Moves no money.
   *
   * Pass your own order id as `idempotencyKey`. After a crash or a page reload, the same
   * call with the same key returns the same transfer and its instructions again.
   */
  async createTransfer(
    request: TransferRequest,
    options: CallOptions & {
      idempotencyKey?: string;
      /** The id this key returned before. Another one is refused. */
      expectedId?: string;
      /**
       * Withdrawal of a route: the most the gateway may keep, in token units. Without it
       * the fee and an announced rise are read from the gateway through `rpc`.
       */
      maxFee?: bigint;
    } = {},
  ): Promise<CreatedTransfer> {
    const check =
      request.asset === "btc"
        ? this.#bitcoin(request, options)
        : await this.#account(request, options);
    const transfer = await this.#send<WireTransfer>("POST", "/v1/transfers", {
      ...options,
      body: request,
      headers: {
        "idempotency-key": options.idempotencyKey ?? crypto.randomUUID(),
      },
    });
    if (options.expectedId && transfer.id !== options.expectedId) {
      throw new VerificationError(
        "wrong_transfer",
        "The API returned another transfer for this request.",
      );
    }
    return {
      ...safe(transfer),
      instructions: await check(transfer),
    };
  }

  /** Includes the full history. */
  getTransfer(id: string, options?: CallOptions): Promise<TransferDetail> {
    return this.#get(id, options);
  }

  /** Recent transfers, newest first. With `address`, only those that touch it. */
  async listTransfers(
    filter: { address?: string; limit?: number; cursor?: string } = {},
    options?: CallOptions,
  ): Promise<TransferPage> {
    const page = await this.#send<WirePage>("GET", "/v1/transfers", {
      ...options,
      query: filter,
    });
    return { ...page, data: page.data.map(safe) };
  }

  /** "I sent it, where is it?" */
  async lookupTransaction(
    chain: string,
    hash: string,
    options?: CallOptions,
  ): Promise<TransactionLookup> {
    const path = `/v1/transactions/${encodeURIComponent(chain)}/${encodeURIComponent(hash)}`;
    const found = await this.#send<WireLookup>("GET", path, options);
    return { ...found, transfers: found.transfers.map(safe) };
  }

  /**
   * Resolves when waiting stops making sense: the transfer is final, or it is
   * `action_required` or `on_hold`. To go on after one of those, pass its version as `after`.
   * Survives lost connections. Stop it with `signal`.
   */
  async waitForTransfer(
    id: string,
    options: CallOptions & {
      after?: number;
      onUpdate?: (transfer: TransferDetail) => void;
    } = {},
  ): Promise<TransferDetail> {
    let version = options.after ?? 0;
    let pause = FIRST_PAUSE;
    for (;;) {
      const started = Date.now();
      try {
        const transfer = await this.#get(id, options, version);
        if (transfer.version > version) {
          version = transfer.version;
          pause = FIRST_PAUSE;
          options.onUpdate?.(transfer);
          if (
            transfer.final ||
            transfer.status === "action_required" ||
            transfer.status === "on_hold"
          )
            return transfer;
          continue;
        }
        // The server held the request, so asking again at once costs nothing.
        if (Date.now() - started >= (HOLD * 1000) / 2) continue;
      } catch (error) {
        const temporary =
          error instanceof ConnectionError ||
          (error instanceof ApiError && RETRYABLE.has(error.status));
        if (!temporary) throw error;
      }
      await sleep(pause, options.signal);
      pause = Math.min(pause * 1.5, LONGEST_PAUSE);
    }
  }

  async #get(
    id: string,
    options: CallOptions = {},
    afterVersion = 0,
  ): Promise<TransferDetail> {
    const hold = afterVersion ? HOLD : 0;
    const query = hold ? { wait: hold, after_version: afterVersion } : {};
    return safe(
      await this.#send<WireDetail>(
        "GET",
        `/v1/transfers/${encodeURIComponent(id)}`,
        { ...options, query, hold },
      ),
    );
  }

  #bitcoin(request: TransferRequest, options: CallOptions) {
    const { bridge } = this.#options;
    if (!bridge) throw new RangeError("set `bridge` to create transfers");
    const decimals =
      request.destination_chain === chains.stellarTestnet ? 8 : 7;
    if (request.amount.decimals !== decimals)
      throw new RangeError(`the amount needs ${decimals} decimals`);
    return (transfer: WireTransfer) =>
      this.#check(bridge, request, transfer, options);
  }

  /** The same for an asset of a network with accounts, which is loaded only now. */
  async #account(
    request: TransferRequest,
    options: CallOptions & { maxFee?: bigint },
  ) {
    const { routes = [], rpc, passphrase } = this.#options;
    const { checkTransfer } = await import("./vaults/transfer.ts");
    return checkTransfer(request, {
      routes,
      ...(rpc && { rpc }),
      ...(passphrase && { passphrase }),
      fetch: this.#fetch,
      ...(options.signal && { signal: options.signal }),
      ...(options.maxFee !== undefined && { maxFee: options.maxFee }),
    });
  }

  async #check(
    bridge: string,
    request: TransferRequest,
    transfer: WireTransfer,
    options: CallOptions,
  ): Promise<Instructions | null> {
    const action = transfer.next_action;
    switch (action?.type) {
      case undefined:
      case "add_trustline":
      case "claim_refund":
        return null;
      case "send_to_address": {
        const { deposit_address: answer, amount } = action;
        const { refund_address: refundAddress, recipient } = request;
        if (!refundAddress)
          throw new RangeError("a deposit needs a refund_address");
        if (answer.derivation.type !== "bitcoin_p2wsh") {
          throw new VerificationError(
            "unsupported",
            "This kind of address needs a newer version of the toketoke package.",
          );
        }
        if (
          amount.units !== request.amount.units ||
          amount.decimals !== request.amount.decimals
        ) {
          throw new VerificationError(
            "wrong_amount",
            "The API asks for a different amount than you requested.",
          );
        }
        const vault = await this.#vault(bridge, options);
        const terms = {
          bridge,
          recipient,
          refundAddress,
          salt: answer.derivation.salt,
          ...this.#network,
        };
        const own = await depositAddress(terms, vault);
        if (
          answer.derivation.version !== vault.version ||
          own.address !== answer.address
        ) {
          throw new VerificationError(
            "wrong_address",
            `Deposits to ${answer.address} would not credit ${recipient}.`,
          );
        }
        if (amount.units < vault.minimum) {
          throw new VerificationError(
            "below_minimum",
            "The amount is below the smallest deposit the bridge credits.",
          );
        }
        const { operators, cosigners, refundAfter } = vault;
        return {
          type: action.type,
          ...own,
          amount,
          minimum: { units: vault.minimum, decimals: 8 },
          refundAfter,
          operators: {
            threshold: operators.threshold,
            total: operators.keys.length,
          },
          cosigners: {
            threshold: cosigners.threshold,
            total: cosigners.keys.length,
          },
        };
      }
      case "invoke_stellar_contract": {
        const { sender: owner, recipient, amount } = request;
        if (!owner) throw new RangeError("a withdrawal needs a sender");
        const salt = await transferSalt(transfer.id);
        const own = await withdrawalRequest({
          bridge,
          owner,
          recipient,
          units: amount.units,
          salt,
          ...this.#network,
        });
        const theirs = action.arguments
          .map((argument) => argument.value)
          .join();
        const ours = own.arguments.map((argument) => argument.value).join();
        if (
          action.contract !== bridge ||
          action.function !== own.function ||
          theirs !== ours
        ) {
          throw new VerificationError(
            "wrong_call",
            "The API asks the user to sign something other than this withdrawal.",
          );
        }
        return { type: action.type, ...own };
      }
      default:
        throw new VerificationError(
          "unsupported",
          "This transfer needs a newer version of the toketoke package.",
        );
    }
  }

  async #vault(bridge: string, options: CallOptions): Promise<BridgeVault> {
    const { vault, rpc } = this.#options;
    if (vault) return vault;
    if (!rpc)
      throw new RangeError("set `rpc` or `vault` to check deposit addresses");
    return readVault(bridge, {
      rpc,
      fetch: this.#fetch,
      ...(options.signal && { signal: options.signal }),
    });
  }

  get #network(): { bitcoinNetwork?: BitcoinNetwork } {
    const { bitcoinNetwork } = this.#options;
    return bitcoinNetwork ? { bitcoinNetwork } : {};
  }

  get #fetch(): Fetch {
    // Browsers refuse a fetch called as a method of another object.
    const given = this.#options.fetch;
    return given
      ? (url, init) => given(url, init)
      : (url, init) => fetch(url, init);
  }

  async #send<T>(
    method: "GET" | "POST",
    path: string,
    options: CallOptions & {
      query?: Record<string, string | number | undefined>;
      body?: unknown;
      headers?: Record<string, string>;
      hold?: number;
    } = {},
  ): Promise<T> {
    const url = new URL(path, this.#options.baseUrl);
    for (const [name, value] of Object.entries(options.query ?? {})) {
      if (value !== undefined) url.searchParams.set(name, String(value));
    }
    const headers: Record<string, string> = {
      accept: "application/json",
      ...options.headers,
    };
    if (options.body !== undefined)
      headers["content-type"] = "application/json";
    const body = JSON.stringify(options.body, (_, v: unknown) =>
      typeof v === "bigint" ? v.toString() : v,
    );
    const timeout =
      (this.#options.timeout ?? 15_000) + (options.hold ?? 0) * 1000;

    for (let attempt = 1; ; attempt++) {
      let failure: ApiError | ConnectionError;
      try {
        const limit = AbortSignal.timeout(timeout);
        const response = await this.#fetch(url, {
          method,
          headers,
          signal: options.signal
            ? AbortSignal.any([options.signal, limit])
            : limit,
          ...(body !== undefined && { body }),
        });
        if (response.ok) {
          const answer = JSON.parse(await response.text(), amounts) as T | null;
          if (!answer) throw new TypeError("empty answer");
          return answer;
        }
        const after = Number(response.headers.get("retry-after") ?? Number.NaN);
        const problem = (await response
          .json()
          .catch(() => ({}))) as Partial<Problem>;
        failure = new ApiError(
          response.status,
          problem,
          Number.isFinite(after) ? after : null,
        );
      } catch (cause) {
        options.signal?.throwIfAborted();
        failure = new ConnectionError(`No answer from ${url.host}`, { cause });
      }
      const wait = failure instanceof ApiError ? failure.retryAfter : null;
      const hopeless =
        failure instanceof ApiError && !RETRYABLE.has(failure.status);
      if (hopeless || attempt === ATTEMPTS || (wait ?? 0) > PATIENCE)
        throw failure;
      await sleep(
        Math.max((wait ?? 0) * 1000, backoff(attempt)),
        options.signal,
      );
    }
  }
}
