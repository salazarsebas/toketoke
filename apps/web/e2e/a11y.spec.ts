import { AxeBuilder } from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

import { BTC, REFUND, transaction, USER } from "../mock/data.ts";
import { control } from "./helpers.ts";

export const PAGES = [
  "/",
  "/transfer/",
  "/withdraw/",
  "/transparency/",
  "/thruput/",
  "/thruput/?to=stellar",
  "/assets/",
  "/assets/tkbtc/",
  "/assets/tketh/",
  "/activity/",
  "/developers/",
  "/developers/api/",
  "/404.html",
];

async function clean(page: Page, name: string) {
  await page.waitForLoadState("networkidle");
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

for (const scheme of ["light", "dark"] as const) {
  for (const width of [320, 1440]) {
    test(`axe, ${scheme}, ${width}`, async ({ page, request }) => {
      test.setTimeout(120_000);
      await control(request, "reset");
      await page.setViewportSize({ width, height: 900 });
      await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
      for (const path of PAGES) {
        await page.goto(path);
        await clean(page, path);
      }
      await page.goto("/transfer/");
      await expect(page.locator("#amt-limits")).toContainText("per transfer");
      await page.getByLabel("You send").fill("0.001");
      await page.getByLabel("Your own Bitcoin address").fill(REFUND);
      await page.getByLabel("Recipient on Stellar").fill(USER);
      await expect(page.locator("#gets")).not.toBeEmpty();
      await clean(page, "filled form");
      await page.getByRole("button", { name: "Get a deposit address" }).click();
      await expect(page.locator("#address")).toBeVisible();
      await clean(page, "deposit address");
      const id = new URL(page.url()).searchParams.get("id")!;
      await control(request, "advance", {
        id,
        change: {
          status: "confirming",
          step: "confirming",
          source_transaction: transaction(BTC, 1),
        },
      });
      await page.reload();
      await expect(page.locator("#view h1")).toContainText("Counting");
      await clean(page, "confirming");
      // A network with a vault: its form, its way back out and its address.
      await page.goto("/withdraw/?asset=sol");
      await clean(page, "withdraw sol");
      await page.goto("/transfer/?asset=strk");
      await expect(page.locator("#amt-limits")).toContainText("per transfer");
      await page.getByRole("button", { name: /STRK/ }).first().click();
      await clean(page, "picker");
      await page.keyboard.press("Escape");
      await page.getByLabel("You send").fill("50");
      await page.getByLabel("Recipient on Stellar").fill(USER);
      await page
        .getByLabel(/^Your (Ethereum|Solana|Starknet) address/)
        .fill(`0x04${"a3".repeat(31)}`);
      await page.getByRole("button", { name: /asks for a memo/ }).click();
      await clean(page, "strk form");
      await page.getByRole("button", { name: "Get a deposit address" }).click();
      await expect(page.locator("#address")).toBeVisible();
      await page.locator("details.take-back summary").click();
      await clean(page, "strk address");
    });
  }
}
