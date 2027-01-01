/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access, @typescript-eslint/no-unsafe-return -- reads loose XDR */
import { createHash } from "node:crypto";

import { AxeBuilder } from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import {
  Address,
  Networks,
  scValToNative,
  StrKey,
  TransactionBuilder,
} from "@stellar/stellar-sdk";
import {
  addressFromBase58,
  deserializeTransaction,
  gasAmount,
} from "@thruputchain/client";
import { DefaultWallet, ERC20 } from "@thruputchain/client/contracts";
import { NATIVE_TOKEN_ADDRESS } from "@thruputchain/protocol";

import { USER } from "../mock/data.ts";
import { THRUPUT } from "../mock/thruput.ts";
import { Bridge } from "../src/lib/thruput/bridge.ts";
import { control, varial, watch } from "./helpers.ts";
import { ADDRESS, thruputWallet } from "./thruput-wallet.ts";

const faults = (page: Page, data: object) =>
  page.request.post("/__mock/thruput", { data });

/** What was sent to the Stellar RPC, as the call it makes. */
function called(sent: string) {
  const tx = TransactionBuilder.fromXDR(sent, Networks.TESTNET) as any;
  const read = (v: any) => (typeof v === "function" ? v.call(undefined) : v);
  const call = read(tx.operations[0].func.invokeContract);
  return {
    contract: Address.fromScAddress(read(call.contractAddress)).toString(),
    name: String(read(call.functionName)),
    args: read(call.args).map((a: any) => scValToNative(a)) as unknown[],
  };
}

async function clean(page: Page, name: string) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(
    violations.map(
      (v) =>
        `${name}: ${v.id} ${v.nodes
          .slice(0, 3)
          .map((n) => n.target.join(" "))
          .join(" | ")}`,
    ),
  ).toEqual([]);
  const wide = await page.evaluate(
    () =>
      document.documentElement.scrollWidth -
      document.documentElement.clientWidth,
  );
  expect(wide, `${name} scrolls sideways`).toBeLessThanOrEqual(0);
}

async function fillBurn(page: Page, amount = "3", to = USER) {
  await page.goto("/thruput/?to=stellar");
  await page.getByRole("button", { name: "Connect Test Wallet" }).click();
  await expect(page.locator("#burn-wallet")).toContainText("Connected");
  await page.getByLabel("You burn").fill(amount);
  await page.getByLabel("Recipient on Stellar").fill(to);
}
const review = (page: Page) =>
  page.getByRole("button", { name: "Check and continue" }).click();
const signBurn = (page: Page) =>
  page.getByRole("button", { name: "Burn with your Thruput wallet" }).click();

test.beforeEach(async ({ request }) => {
  await control(request, "reset");
});

for (const width of [390, 1440]) {
  test.describe(`${width} wide`, () => {
    test.use({ viewport: { width, height: 900 } });

    test("locks XLM for Thruput and follows it", async ({ page, request }) => {
      const errors = watch(page);
      await varial(page);
      await page.goto("/thruput/");
      await expect(page.locator("#reset-note")).toContainText("can be reset");
      await expect(page.locator("#lock")).toContainText(
        "No guardian takes part",
      );
      await clean(page, "form");
      await page.getByLabel("You lock").fill("5");
      await page.getByLabel("Recipient on Thruput").fill(ADDRESS);
      await expect(page.locator("#lock-gets")).toHaveText("4.9900000 tkXLM");
      await review(page);
      await expect(page.locator(".sign")).toContainText(
        THRUPUT.contracts.escrow,
      );
      await expect(page.locator(".sign")).toContainText(ADDRESS);
      await clean(page, "to sign");
      await page
        .getByRole("button", { name: "Sign with your Stellar wallet" })
        .click();
      await expect(page).toHaveURL(/\?lock=[0-9a-f]{64}$/);
      await expect(page.locator("#view h2")).toHaveText(
        "On the way to Thruput",
      );
      await expect(page.locator(".track")).toContainText("Proven on Thruput");
      await clean(page, "lock under way");

      const { sent } = await control(request, "faults");
      const call = called(sent);
      expect(call.contract).toBe(THRUPUT.contracts.escrow);
      expect(call.name).toBe("lock");
      const [owner, salt, units, recipient, maxFee] = call.args as [
        string,
        Buffer,
        bigint,
        Buffer,
        bigint,
      ];
      expect(owner).toBe(USER);
      expect(units).toBe(50_000_000n);
      expect(maxFee).toBe(100_000n);
      expect(new Uint8Array(recipient)).toEqual(
        new Uint8Array(addressFromBase58(ADDRESS)),
      );
      // The id in the address bar is the one the escrow will return.
      expect(new URL(page.url()).searchParams.get("lock")).toBe(
        createHash("sha256")
          .update(new Address(owner).toScVal().toXDR())
          .update(salt)
          .digest("hex"),
      );

      await faults(page, { lock: "completed" });
      await page.reload();
      await expect(page.locator("#view h2")).toHaveText(
        "4.9900000 tkXLM arrived on Thruput",
      );
      await expect(
        page.getByRole("link", { name: "The lock on Stellar" }),
      ).toHaveAttribute("href", /stellar\.expert\/explorer\/testnet\/tx\//);
      await clean(page, "lock done");
      expect(errors).toEqual([]);
    });

    test("burns tkXLM for Stellar and follows it", async ({ page }) => {
      const errors = watch(page);
      const wallet = await thruputWallet(page);
      await fillBurn(page);
      await expect(page.locator("#burn")).toContainText("cannot be undone");
      await expect(page.locator("#burn-gets")).toHaveText("2.9000000 XLM");
      await expect(page.locator("#burn")).toContainText("Storage on Thruput");
      await expect(page.locator("#burn-coins")).toContainText(
        "1.4000000 of Thruput's native coin",
      );
      await expect(page.locator("#burn")).toContainText(
        "0.0026000 of Thruput's native coin",
      );
      await expect(
        page.getByRole("link", { name: "Futurenet's faucet" }),
      ).toHaveCount(0);
      await review(page);
      await expect(page.locator("#burn-problem")).toContainText("Tick the box");
      expect(wallet.asked).not.toContain("signTransaction");
      await page
        .getByLabel("I understand that a burn cannot be undone")
        .check();
      await review(page);
      await expect(page.locator(".sign")).toContainText(THRUPUT.bridge_address);
      const shown = page.locator(".sign dl").last();
      await clean(page, "burn to sign");
      const asShown = (await shown.textContent())!;
      await signBurn(page);
      await expect(page).toHaveURL(/\?burn=7$/);
      await expect(page.locator("#view h2")).toHaveText(
        "On the way back to Stellar",
      );
      await expect(page.locator(".track")).toContainText("Guardians sign");
      await clean(page, "burn under way");
      // The signed call names our token and, inside, the recipient's key.
      expect(wallet.submitted).toContain(THRUPUT.bridge);
      expect(wallet.submitted).toContain(
        Buffer.from(StrKey.decodeEd25519PublicKey(USER)).toString("hex"),
      );
      expect(wallet.asked).toContain("submitTransaction");

      // Three calls in one: allow exactly the price, burn, take the allowance back.
      const { invocation } = deserializeTransaction(
        Buffer.from(wallet.signed.slice(2), "hex"),
      );
      const signed = DefaultWallet.v0_1.execute.decodeArgs(invocation.calldata);
      const bridge = addressFromBase58(THRUPUT.bridge_address);
      const gas = gasAmount(1n);
      const expected = [
        ERC20.v0_1.adjustAllowance.invocation(NATIVE_TOKEN_ADDRESS, gas, {
          spender: bridge,
          difference: BigInt(THRUPUT.deposits.bridge.burn),
        }),
        Bridge.v0_1.burn.invocation(bridge, gas, {
          units: 30_000_000n,
          recipient: {
            kind: 0n,
            key: new Uint8Array(StrKey.decodeEd25519PublicKey(USER)) as never,
          },
        }),
        ERC20.v0_1.deleteAllowance.invocation(NATIVE_TOKEN_ADDRESS, gas, {
          spender: bridge,
        }),
      ];
      // A wallet that cannot name the burn shows these two, and the page showed them before.
      for (const bytes of [
        signed.calls[1]!.entrypoint,
        signed.calls[1]!.calldata,
      ])
        expect(asShown).toContain(`0x${Buffer.from(bytes).toString("hex")}`);
      const plain = (target: Uint8Array, entry: Uint8Array, data: Uint8Array) =>
        [target, entry, data].map((b) => Buffer.from(b).toString("hex"));
      expect(
        signed.calls.map((c) => plain(c.target, c.entrypoint, c.calldata)),
      ).toEqual(
        expected.map((i) => plain(i.invoked_address, i.entrypoint, i.calldata)),
      );

      await faults(page, { burn: "completed" });
      await page.reload();
      await expect(page.locator("#view h2")).toHaveText(
        "2.9000000 XLM paid on Stellar",
      );
      await expect(
        page.getByRole("link", { name: "The payment on Stellar" }),
      ).toBeVisible();
      await clean(page, "burn done");
      expect(errors).toEqual([]);
    });
  });
}

test("says what each reason for a hold means", async ({ page }) => {
  for (const [reason, words] of [
    ["refused", "does not exist on Stellar"],
    ["limit_reached", "refills over time"],
    ["stopped", "watcher has stopped payouts"],
  ] as const) {
    await faults(page, { burn: "on_hold", reason });
    await page.goto("/thruput/?burn=7");
    await expect(page.locator("#view h2")).toContainText("On hold");
    await expect(page.locator("#view .note")).toContainText(words);
  }
  await clean(page, "on hold");
});

test("refuses what would be lost before anything is signed", async ({
  page,
}) => {
  const wallet = await thruputWallet(page);
  await page.goto("/thruput/");
  await page.getByLabel("You lock").fill("1");
  await expect(page.locator("#lock-amount-note")).toContainText(
    "Lock at least 2.0100000",
  );
  await page.getByLabel("You lock").fill("1001.1");
  await expect(page.locator("#lock-amount-note")).toContainText("largest");
  await page.getByLabel("You lock").fill("5");
  for (const [to, words] of [
    [USER, "Stellar address"],
    ["not-an-address", "not a Thruput address"],
    ["11111111111111111111111111111111", "Nothing can be received"],
    [THRUPUT.bridge_address, "Nothing can be received"],
  ] as const) {
    await page.getByLabel("Recipient on Thruput").fill(to);
    await review(page);
    await expect(page.locator("#lock-to-note")).toContainText(words);
    await expect(page.locator(".sign")).toHaveCount(0);
  }

  await control(page.request, "faults", { account: "missing" });
  await fillBurn(page);
  await page.getByLabel("I understand that a burn cannot be undone").check();
  await review(page);
  await expect(page.locator("#burn-to-note")).toContainText("does not exist");
  await expect(page.locator(".sign")).toHaveCount(0);
  await page.getByLabel("Recipient on Stellar").fill(THRUPUT.contracts.escrow);
  await review(page);
  await expect(page.locator("#burn-to-note")).toContainText("is lost");
  expect(wallet.asked).not.toContain("signTransaction");
});

test("burns nothing when the wallet or the node is not as expected", async ({
  page,
}) => {
  const wallet = await thruputWallet(page);
  wallet.otherNetwork = true;
  await page.goto("/thruput/?to=stellar");
  await page.getByRole("button", { name: "Connect Test Wallet" }).click();
  await expect(page.locator("#burn-wallet")).toContainText("another network");

  wallet.otherNetwork = false;
  await faults(page, { node: "other_network" });
  await fillBurn(page);
  await page.getByLabel("I understand that a burn cannot be undone").check();
  await review(page);
  await signBurn(page);
  await expect(page.locator(".sign")).toContainText("another network");
  expect(wallet.asked).not.toContain("signTransaction");

  await faults(page, { node: "" });
  wallet.refuse = true;
  await signBurn(page);
  await expect(page.locator(".sign")).toContainText("Nothing was burned");
  expect(wallet.asked).not.toContain("submitTransaction");
});

test("burns nothing with a wallet that signs one call only", async ({
  page,
}) => {
  const wallet = await thruputWallet(page);
  wallet.single = true;
  await fillBurn(page);
  await page.getByLabel("I understand that a burn cannot be undone").check();
  await review(page);
  await signBurn(page);
  await expect(page.locator(".sign")).toContainText("Nothing was burned");
  expect(wallet.asked).not.toContain("signTransaction");
});

test("burns nothing when the bridge asks another price for storage", async ({
  page,
}) => {
  const wallet = await thruputWallet(page);
  await faults(page, { price: true });
  await fillBurn(page);
  await page.getByLabel("I understand that a burn cannot be undone").check();
  await review(page);
  await signBurn(page);
  await expect(page.locator(".sign")).toContainText("another price");
  expect(wallet.asked).not.toContain("signTransaction");
});

test("says in words that the escrow is full", async ({ page }) => {
  await varial(page);
  await faults(page, { tooMuch: true });
  await page.goto("/thruput/");
  await page.getByLabel("You lock").fill("5");
  await page.getByLabel("Recipient on Thruput").fill(ADDRESS);
  await review(page);
  await page
    .getByRole("button", { name: "Sign with your Stellar wallet" })
    .click();
  await expect(page.locator(".sign")).toContainText("The escrow is full");
});

test("says when the escrow cannot take more", async ({ page }) => {
  await faults(page, { full: true });
  await page.goto("/thruput/");
  await page.getByLabel("You lock").fill("5");
  await expect(page.locator("#lock-amount-note")).toContainText(
    "takes only 3.0000000 XLM more",
  );
});

test("does not offer to burn again when the outcome is not known", async ({
  page,
}) => {
  const wallet = await thruputWallet(page);
  wallet.lose = true;
  // The node knows no receipt of it: the test reads what the page says meanwhile.
  await page.route("**/thruput-rpc", async (route) => {
    const body = route.request().postDataJSON() as {
      id: number;
      method: string;
    };
    if (!/getTransaction(Status|Receipt)/.test(body.method))
      return route.continue();
    await route.fulfill({
      json: {
        jsonrpc: "2.0",
        id: body.id,
        error: { code: -32000, message: "not found" },
      },
    });
  });
  await fillBurn(page);
  await page.getByLabel("I understand that a burn cannot be undone").check();
  await review(page);
  await signBurn(page);
  await expect(page).toHaveURL(/\?tx=[1-9A-HJ-NP-Za-km-z]{32,44}$/);
  await expect(page.locator("#view")).toContainText("Do not burn again");
  await expect(
    page.getByRole("button", { name: "Burn with your Thruput wallet" }),
  ).toHaveCount(0);
});

test("says where to get a wallet when there is none", async ({ page }) => {
  await page.goto("/thruput/?to=stellar");
  await expect(page.locator("#burn-wallet")).toContainText(
    "No Thruput wallet found",
  );
  await expect(
    page.getByRole("link", { name: "Thruput Wallet" }),
  ).toBeVisible();
  await clean(page, "no wallet");
});

test("signs nothing that is stopped or that the server names otherwise", async ({
  page,
}) => {
  await faults(page, { status: "stopped" });
  await page.goto("/thruput/");
  await expect(page.locator("#lock-problem")).toContainText("stopped");
  await expect(page.locator("#lock-go")).toBeDisabled();

  await faults(page, { status: "unavailable" });
  await page.goto("/thruput/?to=stellar");
  await expect(page.locator("#burn-go")).toBeDisabled();

  await faults(page, { status: "open", otherEscrow: true });
  await page.goto("/thruput/");
  await expect(page.locator("#server-note")).toContainText("Do not sign");
  await expect(page.locator("#lock-go")).toBeDisabled();
});

test("has no page and no menu entry where the server does not serve it", async ({
  page,
}) => {
  const entry = page.locator('header nav a[href="/thruput/"]');
  await page.goto("/");
  await expect(entry).not.toHaveAttribute("hidden");
  await faults(page, { absent: true });
  await page.goto("/");
  await page.waitForLoadState("networkidle");
  await expect(entry).toBeHidden();
  await page.goto("/thruput/");
  await expect(page.locator("#main h1")).toHaveText("Page not found");
  await expect(page.locator("#thruput form")).toHaveCount(0);
  await expect(entry).toHaveCount(0);
});

for (const scheme of ["light", "dark"] as const) {
  test(`axe, ${scheme}, 320`, async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 900 });
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
    for (const path of [
      "/thruput/",
      "/thruput/?to=stellar",
      "/thruput/?lock=" + "ab".repeat(32),
      "/thruput/?burn=7",
    ]) {
      await page.goto(path);
      await page.waitForLoadState("networkidle");
      await clean(page, path);
    }
  });
}
