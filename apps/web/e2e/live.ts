// Walks a deposit and a withdrawal through a running site and photographs every
// state. The signer is a fresh testnet account that lives as long as this run.
//
//   SHOTS=dir bun e2e/live.ts [http://localhost:8080]
//
// In a lab it pays and mines by itself. On signet it prints the address and waits.
import { randomBytes } from "node:crypto";

import { chromium, expect, type Page } from "@playwright/test";
import { Keypair } from "@stellar/stellar-sdk";

import { segwitAddress } from "../../../packages/sdk/src/address.ts";
import { labCommands } from "../src/lib/lab.ts";
import { freighter, watch } from "./helpers.ts";

const base = process.argv[2] ?? "http://localhost:8080";
const dir = process.env.SHOTS ?? "test-results/live";
const AMOUNT = process.env.AMOUNT ?? "0.001";
const BACK = process.env.BACK ?? "0.0005";
const MINUTES = 60_000;
/** Longest a transfer may take from the payment to done. */
const PATIENCE = Number(process.env.PATIENCE_MINUTES ?? 30) * MINUTES;

const key = Keypair.random();
const funded = await fetch(
  `https://friendbot.stellar.org?addr=${key.publicKey()}`,
);
if (!funded.ok) throw new Error(`friendbot answered ${funded.status}`);

const browser = await chromium.launch();
const context = await browser.newContext({
  baseURL: base,
  viewport: { width: 1440, height: 900 },
});
const page = await context.newPage();
page.setDefaultTimeout(2 * MINUTES);
const errors = watch(page);
await freighter(page, {}, key);

let shots = 0;
async function shot(name: string): Promise<void> {
  const file = `${String(++shots).padStart(2, "0")}-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
  await page.screenshot({ path: `${dir}/${file}.png`, fullPage: true });
  console.log(file);
}

/** One picture for each heading the transfer page shows, until it says it is done. */
async function follow(page: Page): Promise<void> {
  const title = page.locator("#view h1");
  const end = Date.now() + PATIENCE;
  let last = "";
  for (;;) {
    const now = (await title.textContent()) ?? "";
    if (now !== last) {
      last = now;
      await shot(now);
    }
    if (now.startsWith("Done:")) return;
    if (Date.now() > end) throw new Error(`still at "${now}" at ${page.url()}`);
    await page.waitForTimeout(2000);
  }
}

async function deposit(): Promise<boolean> {
  await page.goto("/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  const lab = (await page.locator(".lab-line").count()) > 0;
  await page.getByLabel("You send").fill(AMOUNT);
  await page.getByRole("button", { name: /make a rescue key/ }).click();
  const saved = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download the rescue key" }).click();
  await saved;
  await page.getByLabel("I saved the file").check();
  await page.getByLabel("Recipient on Stellar").fill(key.publicKey());
  const add = page.getByRole("button", { name: "Add tkBTC to my account" });
  const ready = page.locator("#to-check").getByText("can receive tkBTC");
  await expect(add.or(ready)).toBeVisible();
  // A fresh account has not added tkBTC yet.
  if (await add.isVisible()) {
    await add.click();
    await expect(
      page.getByRole("group", { name: "You are about to sign" }),
    ).toBeVisible();
    await shot("trustline to sign");
    await page.getByRole("button", { name: "Sign in my wallet" }).click();
    await expect(ready).toBeVisible();
  }
  await shot("form filled");
  await page.getByRole("button", { name: "Get a deposit address" }).click();
  const shown = page.locator("#address");
  const address = (await shown.getAttribute("aria-label"))!;
  await shot("deposit address");
  if (!lab) {
    console.log(`Send exactly ${AMOUNT} BTC on signet to ${address}`);
    return lab;
  }
  const { pay, mine } = labCommands(address, Number(AMOUNT).toFixed(8));
  for (const [name, command] of [
    ["Send the bitcoin", pay],
    ["Mine blocks to confirm it", mine],
  ] as const) {
    await expect(page.getByRole("group", { name })).toHaveText(command);
    const run = Bun.spawnSync(["sh", "-c", command]);
    if (!run.success) throw new Error(run.stderr.toString());
  }
  return lab;
}

async function withdraw(lab: boolean): Promise<void> {
  await page.goto("/withdraw/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  // Not there if the site still knows the wallet from the deposit.
  await page
    .getByRole("button", { name: "Connect your Stellar wallet" })
    .click({ timeout: 5000 })
    .catch(() => undefined);
  await expect(page.locator("#sender")).toContainText("You have");
  await page.getByLabel("You send").fill(BACK);
  // Nobody keeps the key of this one: the coins are worth nothing.
  await page
    .getByLabel("Recipient on Bitcoin")
    .fill(segwitAddress(0, randomBytes(20), lab ? "regtest" : "signet"));
  await shot("withdrawal form");
  await page.getByRole("button", { name: "Check and continue" }).click();
  await expect(
    page.getByRole("group", { name: "You are about to sign" }),
  ).toBeVisible();
  await shot("withdrawal to sign");
  await page.getByRole("button", { name: "Sign in my wallet" }).click();
  await follow(page);
}

try {
  const lab = await deposit();
  await follow(page);
  await withdraw(lab);
  if (errors.length) throw new Error(errors.join("\n"));
  console.log(`both directions done, ${shots} pictures in ${dir}`);
} catch (error) {
  await shot("failed");
  throw error;
} finally {
  await browser.close();
}
