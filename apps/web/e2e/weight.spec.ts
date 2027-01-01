// What a page costs before a wallet is connected. Sizes are gzipped, as a server sends them.
import { gzipSync } from "node:zlib";

import { expect, test } from "@playwright/test";

import { REFUND, USER } from "../mock/data.ts";
import { control } from "./helpers.ts";

/** Kilobytes of JavaScript. */
const BUDGET = 100;
const PAGES = [
  "/",
  "/transfer/",
  "/withdraw/",
  "/transparency/",
  "/thruput/",
  "/thruput/?to=stellar",
  "/assets/",
  "/assets/tkbtc/",
  "/activity/",
  "/developers/",
  "/developers/api/",
];

test("JavaScript stays under the budget", async ({ page, request }) => {
  await control(request, "reset");
  let scripts: Promise<number>[] = [];
  page.on("response", (r) => {
    if (r.url().endsWith(".js"))
      scripts.push(r.body().then((b) => gzipSync(b).length));
  });
  const weigh = async (name: string) => {
    await page.waitForLoadState("networkidle");
    const kb = (await Promise.all(scripts)).reduce((a, b) => a + b, 0) / 1000;
    console.log(`${name}: ${kb.toFixed(1)} kB JavaScript, gzipped`);
    expect.soft(kb, name).toBeLessThan(BUDGET);
    scripts = [];
  };
  for (const path of PAGES) {
    await page.goto(path);
    await weigh(path);
  }
  // A whole deposit, which also loads the QR code.
  await page.goto("/transfer/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page.getByLabel("You send").fill("0.001");
  await page.getByLabel("Your own Bitcoin address").fill(REFUND);
  await page.getByLabel("Recipient on Stellar").fill(USER);
  scripts = [];
  await page.getByRole("button", { name: "Get a deposit address" }).click();
  await expect(page.getByRole("img", { name: /QR code/ })).toBeVisible();
  await weigh("/transfer/ with its address");
});
