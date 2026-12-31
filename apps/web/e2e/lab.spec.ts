// The build for a local lab. Runs with PUBLIC_BITCOIN_NETWORK=regtest.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

import { BTC, REFUND, transaction, USER } from "../mock/data.ts";
import { control, watch } from "./helpers.ts";

test.beforeEach(async ({ request }) => {
  await control(request, "reset");
});

const clean = async (page: Page) => {
  for (const colorScheme of ["light", "dark"] as const) {
    // Without motion, so that colours are not read halfway through a change of theme.
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  }
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - innerWidth,
    ),
  ).toBeLessThanOrEqual(0);
};

for (const width of [360, 1440]) {
  test(`a deposit in the lab, ${width}`, async ({ page, request }) => {
    const errors = watch(page);
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/transfer/");
    await expect(page.locator(".lab-line")).toBeVisible();
    await expect(page.locator("#transfer")).toContainText(
      "Bitcoin regtest, a chain on this machine",
    );
    await expect(page.locator("#amt-limits")).toContainText("per transfer");
    const back = page.getByLabel("Your own Bitcoin address");
    await back.fill("tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx");
    await expect(page.locator("#back-check")).toContainText("bcrt1");
    await page.getByLabel("You send").fill("0.001");
    await back.fill(REFUND);
    await page.getByLabel("Recipient on Stellar").fill(USER);
    await page.getByRole("button", { name: "Get a deposit address" }).click();
    await expect(page.locator("#address")).toHaveAttribute(
      "aria-label",
      /^bcrt1q[0-9a-z]{58}$/,
    );
    const address = await page.locator("#address").getAttribute("aria-label");
    await expect(
      page.getByRole("group", { name: "Send the bitcoin" }),
    ).toHaveText(new RegExp(`sendtoaddress ${address} 0\\.00100000'$`));
    await expect(
      page.getByRole("group", { name: "Mine blocks to confirm it" }),
    ).toContainText("-generate");
    await clean(page);

    const id = new URL(page.url()).searchParams.get("id")!;
    await control(request, "advance", {
      id,
      change: {
        status: "confirming",
        step: "confirming",
        source_transaction: transaction(BTC, 1),
      },
    });
    await page.getByRole("button", { name: "Check again now" }).click();
    await expect(page.locator("#view")).toContainText("Copy hash");
    await expect(page.locator('a[href*="mempool"]')).toHaveCount(0);
    await expect(page.locator("#view")).not.toContainText("Explorer");
    await clean(page);
    expect(errors).toEqual([]);
  });
}

test("no page of the lab speaks of signet", async ({ page }) => {
  // The developer pages show the examples and the contract, which are for signet.
  for (const path of [
    "/",
    "/withdraw/",
    "/transfer/",
    "/transparency/",
    "/assets/",
    "/assets/tkbtc/",
    "/activity/",
  ]) {
    await page.goto(path);
    await page.waitForLoadState("networkidle");
    await expect(page.locator(".lab-line")).toBeVisible();
    await expect(page.locator("body"), path).not.toContainText(/signet/i);
    await expect(page.locator('a[href*="mempool"]'), path).toHaveCount(0);
  }
});
