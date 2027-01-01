import { describe, expect, test } from "bun:test";

import { verifyWebhook, type WebhookRequest } from "../src/index.ts";

// The example of the Standard Webhooks specification, which the server's test signs too.
const REQUEST = {
  secret: "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw", // gitleaks:allow
  headers: {
    "webhook-id": "msg_p5jXN8AQM9LWM0D4loKWxJek",
    "webhook-timestamp": "1614265330",
    "webhook-signature": "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=",
  },
  body: '{"test": 2432232314}',
} satisfies WebhookRequest;
const NOW = { now: 1_614_265_340_000 };

const changed = (headers: Record<string, string>) => ({
  ...REQUEST,
  headers: { ...REQUEST.headers, ...headers },
});

describe("verifyWebhook", () => {
  test("accepts what the secret signed, in every form it arrives in", async () => {
    expect(await verifyWebhook(REQUEST, NOW)).toBe(true);
    const other = {
      ...REQUEST,
      headers: new Headers(REQUEST.headers),
      body: new TextEncoder().encode(REQUEST.body),
    };
    expect(await verifyWebhook(other, NOW)).toBe(true);
    const signature = `v2,x v1,!!! ${REQUEST.headers["webhook-signature"]}`;
    const several = changed({ "webhook-signature": signature });
    expect(await verifyWebhook(several, NOW)).toBe(true);
  });

  test("refuses anything that was changed", async () => {
    for (const request of [
      { ...REQUEST, body: '{"test":2432232314}' },
      { ...REQUEST, secret: "whsec_AAAAKYqrTwjUPD8ILPZIo2LaLaSw" }, // gitleaks:allow
      changed({ "webhook-id": "msg_other" }),
      changed({ "webhook-timestamp": "1614265331" }),
      changed({ "webhook-signature": "" }),
      changed({ "webhook-signature": "v1,AAAA" }),
      { ...REQUEST, headers: {} },
    ])
      expect(await verifyWebhook(request, NOW)).toBe(false);
  });

  test("refuses one that is more than five minutes away from now", async () => {
    for (const seconds of [-301, 301])
      expect(
        await verifyWebhook(REQUEST, {
          now: (1_614_265_330 + seconds) * 1000,
        }),
      ).toBe(false);
  });
});
