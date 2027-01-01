// An error as a sentence of ours. The server's words are never shown: a hacked server
// could write an address or a request into them.
import { ApiError, VerificationError } from "toketoke";

const VERIFY: Record<string, string> = {
  wrong_address:
    "The address the server sent is not the one computed in your browser, so it is not shown. Do not send anything.",
  wrong_call:
    "The server asked for another signature than this withdrawal needs, so nothing was offered to sign.",
  fee_too_high:
    "The server asked you to allow a higher fee than the gateway announces, so nothing was offered to sign.",
  wrong_memo:
    "The server put another memo on the transfer than you entered, so no address is shown. Do not send anything.",
  wrong_refund:
    "The server put another refund address on the transfer than yours, so no address is shown. Do not send anything.",
  wrong_amount:
    "The server asked for another amount than you entered, so the transfer was dropped.",
  wrong_transfer:
    "The server returned another transfer for this request, so nothing is shown. Do not send anything.",
  below_minimum:
    "This is below the smallest amount the bridge contract credits, so no address is shown.",
  rpc_disagreement:
    "The Stellar servers disagree about the bridge's keys. No address is shown until they agree.",
  bridge_not_found:
    "The bridge contract was not found on Stellar, so no address can be checked.",
  wrong_route:
    "The gateway on Stellar does not belong to the vault this site was built for, so no address is shown. Do not send anything.",
  gateway_not_found:
    "The gateway contract was not found on Stellar, so no address can be checked.",
  unsupported:
    "This page cannot check what the server sent, so it is not shown. Do not send anything.",
};

const CODES: Record<string, string> = {
  invalid_request: "The server could not read the request. Nothing moved.",
  invalid_address:
    "The server does not accept one of the addresses. Check them. Nothing moved.",
  amount_above_maximum: "The amount is above what can move right now.",
  amount_below_minimum: "The amount is below the smallest transfer.",
  decimals_mismatch: "The server could not read the amount. Nothing moved.",
  recipient_cannot_receive:
    "That address can never be paid, because it takes no coins. Use another one. Nothing moved.",
  route_not_found: "The server does not offer this direction. Send nothing.",
  route_paused:
    "This direction is closed right now, so send nothing. Try again later.",
  idempotency_key_reused:
    "The server has another request under this one's key. Reload the page and try again.",
  transfer_not_found: "The server has no transfer with this id.",
  not_found: "The server does not have what was asked for.",
  rate_limited: "Too many requests. Wait a while and try again.",
  chain_unavailable:
    "A chain cannot be read right now. Nothing moved. Try again later.",
  internal: "The server failed. Nothing moved. Try again later.",
};

/** A code is only repeated when it cannot be read as a sentence or an address. */
export const named = (code: string | null): string =>
  code && /^[a-z_]{1,40}$/.test(code) ? ` (code ${code})` : "";

export const problemText = (error: unknown): string => {
  if (error instanceof VerificationError)
    return VERIFY[error.reason] ?? VERIFY["unsupported"]!;
  if (error instanceof ApiError) {
    const text = Object.hasOwn(CODES, error.code)
      ? CODES[error.code]!
      : `The server refused this${named(error.code)}. Nothing moved.`;
    const request = /^req_[0-9a-z]{1,40}$/.test(error.requestId ?? "");
    return request ? `${text} (request ${error.requestId})` : text;
  }
  if (error instanceof RangeError)
    return "This site is not set up to check transfers: it has no contract for this asset.";
  return "The API or Stellar did not answer. Nothing moved. Try again.";
};
