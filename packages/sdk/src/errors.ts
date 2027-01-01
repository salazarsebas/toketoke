import type { Problem } from "./types.ts";

/** Base of every error this package throws on purpose. */
export class ToketokeError extends Error {
  override name = "ToketokeError";
}

/** The API answered with an error. Branch on `code`, and on `status` when the code is new to you. */
export class ApiError extends ToketokeError {
  override name = "ApiError";
  readonly status: number;
  readonly code: string;
  readonly requestId: string | null;
  /** Seconds to wait before repeating the request, when the API said so. */
  readonly retryAfter: number | null;
  /** One entry per field at fault. */
  readonly fields: NonNullable<Problem["errors"]>;

  constructor(
    status: number,
    problem: Partial<Problem>,
    retryAfter: number | null,
  ) {
    super(problem.detail ?? problem.title ?? `HTTP ${status}`);
    this.status = status;
    this.code = problem.code ?? "unknown";
    this.requestId = problem.request_id ?? null;
    this.retryAfter = retryAfter;
    this.fields = problem.errors ?? [];
  }
}

/** No answer arrived. Repeating the same call is safe. */
export class ConnectionError extends ToketokeError {
  override name = "ConnectionError";
}

export type VerificationReason =
  | "below_minimum"
  | "bridge_not_found"
  | "fee_too_high"
  | "gateway_not_found"
  | "rpc_disagreement"
  | "unsupported"
  | "wrong_address"
  | "wrong_amount"
  | "wrong_call"
  | "wrong_memo"
  | "wrong_refund"
  | "wrong_route"
  | "wrong_transfer";

/**
 * Something did not match what you asked for or what the chain says. Do not show the
 * address and do not sign the call.
 */
export class VerificationError extends ToketokeError {
  override name = "VerificationError";
  readonly reason: VerificationReason;

  constructor(
    reason: VerificationReason,
    message: string,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.reason = reason;
  }
}
