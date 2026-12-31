// Walks a deposit and a withdrawal through a running site and photographs every
// state. The signer is a fresh testnet account that lives as long as this run.
//
//   SHOTS=dir bun e2e/live.ts [http://localhost:8080]
//
// In a lab it pays and mines by itself. On signet it prints the address and waits.
//
// A stand-in answers for the wallet. With WALLET=dir it is the wallet itself: dir
// holds the unpacked extension, as Chrome downloads it from its store.
import { randomBytes } from "node:crypto";

import {
  type BrowserContext,
  chromium,
  expect,
  type Page,
} from "@playwright/test";
import { Keypair } from "@stellar/stellar-sdk";

import { segwitAddress } from "../../../packages/sdk/src/address.ts";
import { labCommands } from "../src/lib/lab.ts";
import { varial, watch } from "./helpers.ts";

const base = process.argv[2] ?? "http://localhost:8080";
const dir = process.env.SHOTS ?? "test-results/live";
const AMOUNT = process.env.AMOUNT ?? "0.001";
const BACK = process.env.BACK ?? "0.0005";
const MINUTES = 60_000;
/** Longest a transfer may take from the payment to done. */
const PATIENCE = Number(process.env.PATIENCE_MINUTES ?? 30) * MINUTES;

const options = { baseURL: base, viewport: { width: 1440, height: 900 } };

/** The page of the wallet, when it is the wallet itself. */
let home = "";

/** A browser with the wallet itself, on a new account that was switched to testnet. */
async function withWallet(dir: string): Promise<BrowserContext> {
  const context = await chromium.launchPersistentContext("", {
    ...options,
    channel: "chromium",
    args: [`--disable-extensions-except=${dir}`, `--load-extension=${dir}`],
  });
  const worker =
    context.serviceWorkers()[0] ??
    (await context.waitForEvent("serviceworker"));
  home = `chrome-extension://${new URL(worker.url()).host}/index.html`;
  const tab = await context.newPage();
  await tab.goto(home);
  await tab.getByText("Create new wallet").click();
  const password = `aA1-${randomBytes(12).toString("hex")}`;
  await tab.locator("#new-password-input").fill(password);
  await tab.locator("#confirm-password-input").fill(password);
  await tab.locator("#termsOfUse-input").check({ force: true });
  await tab.getByRole("button", { name: "Confirm" }).click();
  await tab.getByRole("button", { name: "Do this later" }).click();
  await expect(tab.getByText("You’re all set!")).toBeVisible();
  // The way to testnet that the site describes.
  const popup = await context.newPage();
  await popup.goto(home);
  await popup.getByText("Account 1", { exact: true }).first().click();
  await popup.getByTestId("account-sheet-settings").click();
  await popup.getByText("Network", { exact: true }).first().click();
  await popup.locator("select").selectOption({ label: "Test Net" });
  await popup.goto(home);
  await expect(popup.getByText("Fund with Friendbot")).toBeVisible();
  await popup.close();
  // Says yes in every window that the wallet opens to ask.
  context.on("page", (asked) => {
    void (async () => {
      await asked.waitForURL(/#\/(grant-access|sign-transaction)/);
      await asked.getByRole("button", { name: /^(Connect|Confirm)$/ }).click();
    })().catch(() => undefined);
  });
  return context;
}

async function fund(address: string): Promise<void> {
  const funded = await fetch(`https://friendbot.stellar.org?addr=${address}`);
  if (!funded.ok) throw new Error(`friendbot answered ${funded.status}`);
}

const wallet = process.env.WALLET;
const context = wallet
  ? await withWallet(wallet)
  : await (await chromium.launch()).newContext(options);
const page = await context.newPage();
page.setDefaultTimeout(2 * MINUTES);
const errors = watch(page);
const account = await (async () => {
  if (!wallet) {
    const key = Keypair.random();
    await varial(page, {}, key);
    return key.publicKey();
  }
  await page.goto("/transfer/");
  await page.getByRole("button", { name: "Connect wallet" }).click();
  const connected = await page.waitForFunction(() =>
    sessionStorage.getItem("toketoke.wallet"),
  );
  return (await connected.jsonValue())!;
})();
await fund(account);
if (wallet) {
  // It refuses to sign until it has heard of the money.
  const popup = await context.newPage();
  await expect(async () => {
    await popup.goto(home);
    await expect(popup.getByText("10,000").first()).toBeVisible();
  }).toPass({ timeout: MINUTES });
  await popup.close();
}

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
  await page.goto("/transfer/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  const lab = (await page.locator(".lab-line").count()) > 0;
  await page.getByLabel("You send").fill(AMOUNT);
  await page.getByRole("button", { name: /make a rescue key/ }).click();
  const saved = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download the rescue key" }).click();
  await saved;
  await page.getByLabel("I saved the file").check();
  await page.getByLabel("Recipient on Stellar").fill(account);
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
    // The wallet asks first, and then it takes a ledger.
    await expect(ready).toBeVisible({ timeout: MINUTES });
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
  await context.close();
  await context.browser()?.close();
}
