import { base64 } from "@scure/base";

/** A webhook that is older, or from the future, is refused: somebody may be sending it again. */
const TOLERANCE_SECONDS = 300;

export interface WebhookRequest {
  /** `webhook_secret` of the transfer, as the API showed it once: `whsec_...`. */
  secret: string;
  /** Of the request, with lower case names when it is a plain object. */
  headers: Headers | Record<string, string | string[] | undefined>;
  /** Exactly as received. Parsed and written again it is other bytes, and no signature fits. */
  body: string | Uint8Array;
}

/**
 * Whether a webhook comes from the server that holds the secret, and is recent.
 *
 * An attempt can arrive twice, and changes can arrive out of order: drop a `webhook-id` you
 * have seen, and a transfer whose `version` is not above the one you have.
 */
export async function verifyWebhook(
  { secret, headers, body }: WebhookRequest,
  { now = Date.now() }: { now?: number } = {},
): Promise<boolean> {
  const header = (name: string) => {
    const value =
      headers instanceof Headers ? headers.get(name) : headers[name];
    return typeof value === "string" ? value : "";
  };
  const id = header("webhook-id");
  const timestamp = header("webhook-timestamp");
  const age = now / 1000 - Number(timestamp);
  if (!id || !/^\d+$/.test(timestamp) || Math.abs(age) > TOLERANCE_SECONDS)
    return false;
  const key = await crypto.subtle.importKey(
    "raw",
    decode(secret.replace(/^whsec_/, "")),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const text = typeof body === "string" ? body : new TextDecoder().decode(body);
  const signed = new TextEncoder().encode(`${id}.${timestamp}.${text}`);
  for (const part of header("webhook-signature").split(" ")) {
    const [version, signature] = part.split(",");
    if (version !== "v1" || !signature) continue;
    let bytes: Uint8Array<ArrayBuffer>;
    try {
      bytes = decode(signature);
    } catch {
      continue;
    }
    // Compares in constant time.
    if (await crypto.subtle.verify("HMAC", key, bytes, signed)) return true;
  }
  return false;
}

function decode(text: string): Uint8Array<ArrayBuffer> {
  return new Uint8Array(base64.decode(text));
}
