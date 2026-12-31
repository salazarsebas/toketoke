// Screenshots of every surface, both themes, two widths. Needs `bun run build:mock`.
import { chromium } from "@playwright/test";

import { BTC, REFUND, transaction, USER } from "../mock/data.ts";
import { start } from "../mock/server.ts";

const dir = process.env.SHOTS ?? "test-results/shots";
const server = start(8797);
const base = server.url.href.replace(/\/$/, "");
const browser = await chromium.launch();
const post = (path: string, body: object = {}) =>
  fetch(`${base}/__mock/${path}`, {
    method: "POST",
    body: JSON.stringify(body),
  });

for (const scheme of ["light", "dark"] as const) {
  for (const width of [390, 1440]) {
    await post("reset");
    const context = await browser.newContext({
      viewport: { width, height: 900 },
      colorScheme: scheme,
    });
    const page = await context.newPage();
    const shot = async (name: string) => {
      await page.waitForLoadState("networkidle");
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(400);
      await page.screenshot({
        path: `${dir}/${name}-${width}-${scheme}.png`,
        fullPage: true,
      });
    };
    await page.goto(`${base}/transfer/`);
    await page.getByLabel("You send").fill("0.25");
    await page.getByLabel("Your own Bitcoin address").fill(REFUND);
    await page.getByLabel("Recipient on Stellar").fill(USER);
    await shot("deposit");
    await page.getByRole("button", { name: "Get a deposit address" }).click();
    await page.locator("#address").waitFor();
    await shot("transfer-address");
    const id = new URL(page.url()).searchParams.get("id")!;
    await post("advance", {
      id,
      change: {
        status: "confirming",
        step: "confirming",
        source_transaction: transaction(BTC, 1),
      },
      detail: "Bitcoin transaction seen in block 231904.",
    });
    await page.reload();
    await shot("transfer-confirming");
    for (const [name, path] of [
      ["withdraw", "/withdraw/"],
      ["home", "/"],
      ["transparency", "/transparency/"],
      ["assets", "/assets/"],
      ["tkbtc", "/assets/tkbtc/"],
      ["tketh", "/assets/tketh/"],
      ["activity", "/activity/"],
      ["developers", "/developers/"],
      ["api", "/developers/api/"],
    ] as const) {
      await page.goto(base + path);
      await shot(name);
    }
    await context.close();
  }
}
await browser.close();
await server.stop();
