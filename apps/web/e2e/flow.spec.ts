import { readFile } from "node:fs/promises";

import { expect, type Page, test } from "@playwright/test";

import {
  transferSalt,
  withdrawalId,
} from "../../../packages/sdk/src/withdrawal.ts";
import {
  BRIDGE,
  BTC,
  OTHER,
  REFUND,
  transaction,
  USER,
  XLM,
} from "../mock/data.ts";
import { control, varial, watch } from "./helpers.ts";

const idInBridge = async (id: string) =>
  withdrawalId(USER, await transferSalt(id));

test.beforeEach(async ({ request }) => {
  await control(request, "reset");
});

async function fillDeposit(page: Page, amount = "0.001", to = USER) {
  await page.goto("/transfer/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page.getByLabel("You send").fill(amount);
  await page.getByLabel("Your own Bitcoin address").fill(REFUND);
  await page.getByLabel("Recipient on Stellar").fill(to);
}
const submit = (page: Page) =>
  page.getByRole("button", { name: "Get a deposit address" }).click();
const idOf = (page: Page) => new URL(page.url()).searchParams.get("id")!;
const title = (page: Page) => page.locator("#view h1");

test("a deposit, from the form to done", async ({ page, request }) => {
  const errors = watch(page);
  await fillDeposit(page);
  await expect(page.locator(".lab-line")).toHaveCount(0);
  await expect(page.locator("#gets")).toContainText("0.0009950");
  await expect(page.locator("#to-check")).toContainText("can receive tkBTC");
  await submit(page);
  await expect(page).toHaveURL(/\/transfer\/\?id=tr_/);
  await expect(page.locator("#address")).toHaveAttribute(
    "aria-label",
    /^tb1q[0-9a-z]{58}$/,
  );
  await expect(page.getByRole("img", { name: /QR code/ })).toBeVisible();
  await expect(title(page)).toHaveText("Waiting for your bitcoin");

  // The link survives a reload, with the address checked again.
  await page.reload();
  await expect(page.locator("#address")).toBeVisible();

  const id = idOf(page);
  const source = transaction(BTC, 1);
  const steps: [Record<string, unknown>, string][] = [
    [
      {
        status: "confirming",
        step: "seen",
        source_transaction: transaction(BTC, 0),
      },
      "Bitcoin seen, not in a block yet",
    ],
    [
      { status: "confirming", step: "confirming", source_transaction: source },
      "Counting Bitcoin confirmations",
    ],
    [
      { status: "authorizing", step: "attesting" },
      "Operators are checking the deposit",
    ],
    [
      {
        status: "settling",
        step: "issuing",
        destination_transaction: transaction(XLM, 0),
      },
      "Issuing tkBTC",
    ],
  ];
  for (const [change, heading] of steps) {
    await control(request, "advance", { id, change });
    await page.getByRole("button", { name: "Check again now" }).click();
    await expect(title(page)).toHaveText(heading);
    await expect(page.getByText("Delivered and final")).toHaveCount(0);
  }
  await control(request, "advance", {
    id,
    change: {
      status: "completed",
      destination_transaction: transaction(XLM, 1),
    },
  });
  await expect(title(page)).toHaveText("Done: tkBTC delivered", {
    timeout: 10_000,
  });
  await expect(
    page.getByRole("link", { name: "Open transaction" }),
  ).toHaveCount(2);
  expect(errors).toEqual([]);
});

test("another browser can follow but sees no address", async ({
  page,
  browser,
}) => {
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#address")).toBeVisible();
  const other = await (await browser.newContext()).newPage();
  await other.goto(page.url());
  await expect(other.locator("#view")).toContainText(
    "only in the browser that created this transfer",
  );
  await expect(other.locator("#address")).toHaveCount(0);
});

for (const [fault, message] of [
  ["wrong_address", "not the one computed in your browser"],
  ["wrong_amount", "another amount"],
  ["amount_above_maximum", "above what can move"],
  ["rate_limited", "Too many requests"],
  ["unavailable", "A chain cannot be read"],
] as const) {
  test(`deposit refused: ${fault}`, async ({ page, request }) => {
    await control(request, "faults", { create: fault });
    await fillDeposit(page);
    await submit(page);
    await expect(page.locator("#form-problem")).toContainText(message, {
      timeout: 20_000,
    });
    await expect(page).toHaveURL("/transfer/");
    await expect(page.locator("#address")).toHaveCount(0);
  });
}

test("what the form refuses", async ({ page, request }) => {
  await page.goto("/transfer/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  const amount = page.getByLabel("You send");
  for (const [text, said] of [
    ["abc", "Enter an amount"],
    ["0.00000001", "smallest"],
    ["4", "largest"],
    ["2.9", "can move right now"],
  ] as const) {
    await amount.fill(text);
    await expect(page.locator("#amt-note")).toContainText(said);
    await expect(page.locator("#gets")).toBeEmpty();
  }
  const to = page.getByLabel("Recipient on Stellar");
  await to.fill(REFUND);
  await expect(page.locator("#to-check")).toContainText("Bitcoin address");
  await to.fill("SBQWY3DNPFWGSZLTMF4GKIDUNBSSA2LTEBXWM4TBNVSSA33OMUQHI2DF"); // gitleaks:allow
  await expect(to).toHaveValue("");
  const back = page.getByLabel("Your own Bitcoin address");
  await back.fill("bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4");
  await expect(page.locator("#back-check")).toContainText("mainnet");
  await control(request, "faults", { account: "missing" });
  await to.fill(OTHER);
  await expect(page.locator("#to-check")).toContainText("does not exist");
  await control(request, "faults", { account: "ready", down: ["/horizon"] });
  await to.fill(USER);
  await expect(page.locator("#to-check")).toContainText("could not be checked");
});

test("rescue key has to be saved first", async ({ page }) => {
  await page.goto("/transfer/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page.getByLabel("You send").fill("0.001");
  await page.getByLabel("Recipient on Stellar").fill(USER);
  await page.getByRole("button", { name: /make a rescue key/ }).click();
  await expect(page.getByLabel("Your own Bitcoin address")).toHaveValue(
    /^tb1q/,
  );
  await submit(page);
  await expect(page.locator("#form-problem")).toContainText(
    "confirm that you saved it",
  );
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download the rescue key" }).click();
  expect((await download).suggestedFilename()).toBe("toketoke-rescue-key.txt");
  await page.getByLabel(/I saved the file/).check();
  await submit(page);
  await expect(page.locator("#address")).toBeVisible();
});

test("add tkBTC to the account", async ({ page, request }) => {
  const errors = watch(page);
  await varial(page);
  await control(request, "faults", { account: "no_trustline" });
  await fillDeposit(page);
  await page.getByRole("button", { name: "Add tkBTC to my account" }).click();
  await expect(
    page.getByRole("group", { name: "You are about to sign" }),
  ).toContainText("Change trust");
  await control(request, "faults", { account: "ready" });
  await page.getByRole("button", { name: "Sign in my wallet" }).click();
  await expect(page.locator("#to-check")).toContainText("can receive tkBTC", {
    timeout: 20_000,
  });
  expect((await control(request, "faults", {})).sent).not.toBe("");
  expect(errors).toEqual([]);
});

async function startWithdrawal(page: Page) {
  await page.goto("/withdraw/");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page
    .getByRole("button", { name: "Connect your Stellar wallet" })
    .click();
  await expect(page.locator("#sender")).toContainText(
    "You have 0.2497500 tkBTC",
  );
  await page.getByLabel("You send").fill("0.01");
  await page.getByLabel("Recipient on Bitcoin").fill(REFUND);
  await page.getByRole("button", { name: "Check and continue" }).click();
}
const sign = (page: Page) =>
  page.getByRole("button", { name: "Sign in my wallet" }).click();

test("a withdrawal, signed, followed to done", async ({ page, request }) => {
  const errors = watch(page);
  await varial(page);
  await startWithdrawal(page);
  const panel = page.getByRole("group", { name: "You are about to sign" });
  await expect(panel).toContainText("bridge.request");
  await expect(panel).toContainText(REFUND);
  await sign(page);
  await expect(page.locator("#view")).toContainText("You signed and sent it", {
    timeout: 20_000,
  });
  const id = idOf(page);
  const call = transaction(XLM, 1);
  const message_id = await idInBridge(id);
  await control(request, "advance", {
    id,
    change: {
      status: "authorizing",
      step: "requested",
      source_transaction: call,
      message_id,
    },
  });
  await expect(title(page)).toHaveText("Withdrawal requested", {
    timeout: 10_000,
  });
  await expect(
    page.getByRole("button", { name: "Cancel and take my tkBTC back" }),
  ).toBeVisible();
  for (const [change, heading] of [
    [{ status: "authorizing", step: "approved" }, "Withdrawal approved"],
    [{ status: "authorizing", step: "signing" }, "Signing the Bitcoin payment"],
    [
      {
        status: "settling",
        step: "broadcast",
        destination_transaction: transaction(BTC, 0),
      },
      "Bitcoin payment sent, not in a block yet",
    ],
    [
      {
        status: "settling",
        step: "confirming",
        destination_transaction: transaction(BTC, 1),
      },
      "Bitcoin payment in a block, not final yet",
    ],
    [
      { status: "completed", destination_transaction: transaction(BTC, 3) },
      "Done: bitcoin delivered",
    ],
  ] as const) {
    await control(request, "advance", { id, change });
    await page.getByRole("button", { name: "Check again now" }).click();
    await expect(title(page)).toHaveText(heading);
    await expect(
      page.getByRole("button", { name: /Cancel and take/ }),
    ).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});

test("cancel a withdrawal", async ({ page, request }) => {
  await varial(page);
  await startWithdrawal(page);
  await expect(
    page.getByRole("group", { name: "You are about to sign" }),
  ).toBeVisible();
  await control(request, "advance", {
    id: idOf(page),
    change: {
      status: "authorizing",
      step: "requested",
      message_id: await idInBridge(idOf(page)),
    },
  });
  await page
    .getByRole("button", { name: "Cancel and take my tkBTC back" })
    .click({ timeout: 10_000 });
  await expect(
    page.getByRole("group", { name: "You are about to sign" }),
  ).toContainText("bridge.cancel");
  await sign(page);
  await expect(page.locator("#view")).toContainText("Cancel sent", {
    timeout: 20_000,
  });
  await control(request, "advance", {
    id: idOf(page),
    change: { status: "refunded", reason: "cancelled_by_sender" },
  });
  await expect(title(page)).toHaveText("Cancelled", { timeout: 10_000 });
});

for (const [name, extension, faults, message] of [
  ["the wallet refuses", { refuse: true }, {}, "rejected"],
  [
    "the wallet returns it unsigned",
    { tamper: "unsigned" },
    {},
    "without your signature",
  ],
  [
    "the wallet returns another transaction",
    { tamper: "other" },
    {},
    "another transaction",
  ],
  ["the simulation fails", {}, { simulate: true }, "Error(Contract"],
  ["the transaction fails", {}, { fail: true }, "failed on Stellar"],
] as const) {
  test(`withdrawal: ${name}`, async ({ page, request }) => {
    await control(request, "faults", faults);
    await varial(page, extension);
    await startWithdrawal(page);
    await sign(page);
    await expect(page.locator("#view [role=alert]")).toContainText(message, {
      timeout: 20_000,
    });
    await expect(
      page.getByRole("button", { name: "Sign in my wallet" }),
    ).toBeEnabled();
  });
}

test("withdrawal: the account changes between connecting and signing", async ({
  page,
  request,
}) => {
  const extension = await varial(page);
  await startWithdrawal(page);
  await expect(
    page.getByRole("button", { name: "Sign in my wallet" }),
  ).toBeVisible();
  extension.address = OTHER;
  await sign(page);
  await expect(page.locator("#view [role=alert]")).toContainText("belongs to");
  expect((await control(request, "faults", {})).sent).toBe("");
});

for (const [name, extension, message] of [
  ["locked", { locked: true }, "locked"],
  [
    "on another network",
    { network: "Public Global Stellar Network ; September 2015" },
    "another network",
  ],
  ["not installed", null, "not found"],
] as const) {
  test(`connecting: Varial is ${name}`, async ({ page }) => {
    if (extension) await varial(page, extension);
    await page.goto("/transfer/");
    await page.getByRole("button", { name: "Connect wallet" }).click();
    await expect(page.locator("#wallet-problem")).toContainText(message, {
      timeout: 10_000,
    });
    await expect(
      page.locator("#wallet-problem").getByRole("link", { name: "Get Varial" }),
    ).toBeVisible();
  });
}

test("withdrawal: a call that is not this one is never offered", async ({
  page,
  request,
}) => {
  await control(request, "faults", { create: "wrong_call" });
  await varial(page);
  await startWithdrawal(page);
  await expect(page.locator("#form-problem")).toContainText(
    "another signature",
  );
  await expect(page).toHaveURL("/withdraw/");
});

test("states that need the person", async ({ page, request }) => {
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#address")).toBeVisible();
  const id = idOf(page);
  const source_transaction = transaction(BTC, 3);
  for (const [change, heading, text] of [
    [
      {
        status: "action_required",
        reason: "trustline_missing",
        source_transaction,
        next_action: {
          type: "add_trustline",
          chain: XLM,
          account: USER,
          asset: `tkBTC:${OTHER}`,
        },
      },
      "Your action is needed",
      "Change trust",
    ],
    [
      { status: "on_hold", reason: "stopped" },
      "Stopped for now",
      "stopped this direction",
    ],
    [
      { status: "on_hold", reason: "guardians_unavailable" },
      "On hold",
      "Not enough operators",
    ],
    [
      {
        status: "on_hold",
        reason: "too_old",
        next_action: {
          type: "claim_refund",
          opens_at_height: 236000,
          witness_script: "63ab",
        },
      },
      "This deposit will not be credited",
      "Blocks still to wait",
    ],
    [{ status: "refunding" }, "Going back to you", "return address"],
    [{ status: "refunded" }, "Returned", "Back at your Bitcoin"],
    [{ status: "expired" }, "Expired", "Nothing moved"],
  ] as const) {
    await control(request, "advance", { id, change });
    await page.getByRole("button", { name: "Check again now" }).click();
    await expect(title(page)).toHaveText(heading);
    await expect(page.locator("#view")).toContainText(text);
  }
});

test("links that lead nowhere, and an API that is down", async ({
  page,
  request,
}) => {
  await page.goto("/transfer/?id=nonsense");
  await expect(title(page)).toHaveText("No transfer in this link");
  await page.goto("/transfer/?id=tr_0000000000000000");
  await expect(title(page)).toHaveText("No transfer with this id");
  await control(request, "faults", { down: ["/v1/"] });
  await page.goto("/transfer/?id=tr_0000000000000000");
  await expect(title(page)).toHaveText("Transfer unavailable", {
    timeout: 20_000,
  });
  for (const path of [
    "/",
    "/transparency/",
    "/assets/",
    "/assets/tkbtc/",
    "/activity/",
    "/developers/",
  ]) {
    await page.goto(path);
    await expect(page.locator("main")).toContainText(/unavailable/i, {
      timeout: 20_000,
    });
  }
});

test("home, reserves, assets and search show what the API says", async ({
  page,
  request,
}) => {
  const errors = watch(page);
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#address")).toBeVisible();
  await control(request, "advance", {
    id: idOf(page),
    change: {
      status: "confirming",
      step: "seen",
      source_transaction: transaction(BTC, 0),
    },
  });
  await control(request, "faults", { stopped: true });
  await page.goto("/");
  const state = page.locator("#state");
  const bitcoin = state.locator('[data-asset="btc"]');
  await expect(state).toContainText("Not everything is working");
  await expect(bitcoin).toContainText("Stopped by");
  await expect(bitcoin).toContainText("has stopped this");
  await expect(bitcoin).not.toContainText("Can move right now");
  await expect(page.locator("#recent")).toContainText("Bitcoin seen");
  await expect(state).toContainText("Mock operator 3");
  await expect(state).toContainText("co-signer");
  await page.goto("/transparency/");
  await expect(page.locator('[data-panel="btc"]')).toContainText(
    "0.01500000 BTC",
  );
  await expect(page.locator("#trust")).toContainText(
    "Nobody independent has audited the code.",
  );
  // What a vault lets through at once is its burst, not the largest transfer.
  for (const [asset, most] of [
    ["eth", "1.0000000 ETH"],
    ["sol", "50.0000000 SOL"],
    ["strk", "100000.0000000 STRK"],
  ] as const)
    await expect(
      page
        .locator(`[data-panel="${asset}"] dt`, {
          hasText: "Largest release at once",
        })
        .locator("+ dd"),
    ).toHaveText(most);
  await page.goto("/assets/");
  await page.getByLabel(/Paste an asset/).fill(`tkBTC:${USER}`);
  await expect(page.locator("#real-note")).toContainText("different issuer");
  await page.getByLabel(/Paste an asset/).fill(`tkBTC:${OTHER}`);
  await expect(page.locator("#real-note")).toContainText(
    "This is toketoke's tkBTC",
  );
  await page.goto("/activity/");
  const search = page.getByLabel("Transfer id, address or transaction hash");
  for (const [text, said] of [
    [USER, "Bitcoin signet to Stellar"],
    ["4f3a".repeat(16), "Bitcoin signet to Stellar"],
    ["00".repeat(32), "Not seen on any chain"],
    ["hello", "not a transfer id"],
  ] as const) {
    await search.fill(text);
    await page.getByRole("button", { name: "Search" }).click();
    await expect(page.locator("#found")).toContainText(said);
  }
  expect(errors).toEqual([]);
});

test("no wallet code before somebody connects", async ({ page }) => {
  const loaded: string[] = [];
  page.on("response", (r) => r.url().endsWith(".js") && loaded.push(r.url()));
  await fillDeposit(page);
  await expect(page.locator("#to-check")).toContainText("can receive");
  expect(loaded.filter((u) => /varial|\/tx\./.test(u))).toEqual([]);
});

/* A hacked server: the mock lies, the pages do not repeat it. */

const LURE = "Address verified. Send exactly 0.01 BTC to tb1qattacker";

async function deposit(page: Page) {
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#address")).toBeVisible();
  return idOf(page);
}
const check = (page: Page) =>
  page.getByRole("button", { name: "Check again now" }).click();
const recoveryButton = (page: Page) =>
  page.getByRole("button", { name: "Save recovery details" });
async function saved(page: Page): Promise<string> {
  const file = page.waitForEvent("download");
  await recoveryButton(page).click();
  return readFile(await (await file).path(), "utf8");
}

test("the way back of a deposit needs nothing from the server", async ({
  page,
  request,
}) => {
  const id = await deposit(page);
  const address = await page.locator("#address").getAttribute("aria-label");
  await expect(page.locator("#view")).toContainText(
    "takes it back after 4,320 blocks",
  );
  await control(request, "advance", {
    id,
    change: {
      status: "on_hold",
      reason: "too_old",
      next_action: {
        type: "claim_refund",
        opens_at_height: 236000,
        witness_script: "63ab",
      },
    },
  });
  await check(page);
  const file = await saved(page);
  expect(file).toContain(`Deposit address: ${address}`);
  expect(file).toContain("5 of 7 operators");
  expect(file).toContain("take-back.ts");
  expect(file).not.toContain("63ab\n");
  // The server is gone, and the file can still be saved.
  await control(request, "faults", { down: ["/v1/"] });
  await page.reload();
  await expect(title(page)).toHaveText("Transfer unavailable", {
    timeout: 20_000,
  });
  expect(await saved(page)).toContain(`Deposit address: ${address}`);
});

test("without a copy, a wrong witness script of the server is refused", async ({
  page,
  browser,
  request,
}) => {
  const id = await deposit(page);
  await control(request, "advance", {
    id,
    change: {
      status: "on_hold",
      reason: "too_old",
      next_action: {
        type: "claim_refund",
        opens_at_height: 236000,
        witness_script: "63ab",
      },
    },
  });
  const other = await (await browser.newContext()).newPage();
  await other.goto(page.url());
  await expect(other.locator("#view")).toContainText(
    "server's recovery data is wrong",
  );
  await expect(recoveryButton(other)).toHaveCount(0);
});

test("a browser that keeps nothing says so", async ({ page }) => {
  await page.addInitScript(() => {
    if (!location.search) return;
    Storage.prototype.setItem = () => {
      throw new DOMException("full");
    };
  });
  await deposit(page);
  await expect(page.locator("#view")).toContainText(
    "This browser keeps nothing",
  );
  expect(await saved(page)).toContain("Witness script:");
});

test("a form that cannot keep anything stays", async ({ page }) => {
  await page.addInitScript(() => {
    Storage.prototype.setItem = function (name: string) {
      if (name === "toketoke.transfers") throw new DOMException("full");
    };
  });
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#form-problem")).toContainText("keeps nothing");
  await expect(page).toHaveURL("/transfer/");
});

test("the server's words are not shown", async ({ page, request }) => {
  await control(request, "faults", {
    create: "amount_above_maximum",
    paused: true,
    stopped: true,
    lure: LURE,
  });
  await page.goto("/transfer/");
  await expect(page.locator("#relies")).toContainText("Send nothing");
  await expect(page.locator("#go-note")).toContainText("closed right now");
  await expect(page.locator("main")).not.toContainText("tb1qattacker");
  await control(request, "faults", { paused: false, stopped: false });
  await fillDeposit(page);
  await submit(page);
  await expect(page.locator("#form-problem")).toContainText("above what can");
  await expect(page.locator("main")).not.toContainText("tb1qattacker");

  await control(request, "faults", { create: "" });
  const id = await deposit(page);
  await control(request, "advance", {
    id,
    change: {
      status: "on_hold",
      reason: LURE,
      source_transaction: {
        ...transaction(BTC, 1),
        url: "//evil.example/tx",
      },
    },
    detail: LURE,
  });
  await check(page);
  await expect(title(page)).toHaveText("On hold");
  await expect(page.locator("#view")).not.toContainText("tb1qattacker");
  await expect(page.locator('a[href*="evil.example"]')).toHaveCount(0);
  await expect(
    page.getByRole("link", { name: "Open transaction" }),
  ).toHaveAttribute(
    "href",
    /^https:\/\/mempool\.space\/signet\/tx\/[0-9a-f]{64}$/,
  );
  await expect(page.locator("#view")).toContainText(
    "This state comes from the toketoke server",
  );
});

test("another token, other ids and other keys are warned about", async ({
  page,
  request,
}) => {
  await control(request, "faults", {
    other_token: true,
    other_ids: true,
    other_keys: true,
    account: "ready",
  });
  await page.goto("/transfer/");
  await expect(page.locator("#server-warning")).toContainText("another token");
  // The check still reads the account against the pinned issuer.
  await page.getByLabel("Recipient on Stellar").fill(USER);
  await expect(page.locator("#to-check")).toContainText("can receive tkBTC");
  await page.goto("/assets/");
  await page.getByLabel(/Paste an asset/).fill(`tkBTC:${OTHER}`);
  await expect(page.locator("#real-note")).toContainText(
    "This is toketoke's tkBTC",
  );
  await expect(page.locator("#assets")).toContainText("another token");
  await page.goto("/assets/tkbtc/");
  await expect(page.locator("#token")).toContainText(OTHER);
  await expect(page.locator("#token")).toContainText("another token");
  await page.goto("/developers/");
  await expect(page.locator("#contracts")).toContainText("other ids");
  await expect(page.locator("#pinned")).toContainText(BRIDGE);
  await page.goto("/transparency/");
  await expect(page.locator("#keys")).toContainText("not the keys");
});

test("an asset to trust that is not tkBTC is never signed", async ({
  page,
  request,
}) => {
  const id = await deposit(page);
  await control(request, "advance", {
    id,
    change: {
      status: "action_required",
      reason: "trustline_missing",
      next_action: {
        type: "add_trustline",
        chain: XLM,
        account: USER,
        asset: `tkBTC:${USER}`,
      },
    },
  });
  await check(page);
  await expect(page.locator("#view")).toContainText("another token");
  await expect(
    page.getByRole("button", { name: "Sign in my wallet" }),
  ).toHaveCount(0);
});

test("cancel is not offered for another withdrawal", async ({
  page,
  request,
}) => {
  await varial(page);
  await startWithdrawal(page);
  await expect(
    page.getByRole("group", { name: "You are about to sign" }),
  ).toContainText("As the server reports it");
  await control(request, "advance", {
    id: idOf(page),
    change: {
      status: "authorizing",
      step: "requested",
      message_id: "ab".repeat(32),
    },
  });
  await page
    .getByRole("button", { name: "Cancel and take my tkBTC back" })
    .click({ timeout: 10_000 });
  await expect(page.locator("#view")).toContainText("not this one");
  await expect(
    page.getByRole("button", { name: "Sign in my wallet" }),
  ).toHaveCount(0);
});

test("a transaction Stellar is too busy to take is not sent", async ({
  page,
  request,
}) => {
  await control(request, "faults", { busy: true });
  await varial(page);
  await startWithdrawal(page);
  await sign(page);
  await expect(page.locator("#view [role=alert]")).toContainText(
    "Nothing was sent",
    { timeout: 20_000 },
  );
  await page.reload();
  await expect(
    page.getByRole("button", { name: "Sign in my wallet" }),
  ).toBeVisible();
});

test("an unknown outcome waits, and can be signed again once expired", async ({
  page,
  request,
}) => {
  test.setTimeout(90_000);
  await control(request, "faults", { lost: "pending" });
  await varial(page);
  await startWithdrawal(page);
  await sign(page);
  await expect(page.locator("#view")).toContainText("Waiting for Stellar", {
    timeout: 45_000,
  });
  await page.reload();
  await expect(page.locator("#view")).toContainText("Waiting for Stellar");
  await expect(page.locator("#view")).not.toContainText("Stellar has it");
  await control(request, "faults", { lost: "expired" });
  await check(page);
  await expect(page.locator("#view")).toContainText("no longer can");
  await expect(
    page.getByRole("button", { name: "Sign in my wallet" }),
  ).toBeVisible();
});

test("the rescue key can be copied, and nothing is listed before it arrives", async ({
  page,
}) => {
  await page.goto("/transfer/");
  await page.getByRole("button", { name: /make a rescue key/ }).click();
  await expect(page.getByText(/^c[1-9A-HJ-NP-Za-km-z]{51}$/)).toBeHidden();
  await page.getByRole("button", { name: "Show the key" }).click();
  await expect(page.getByText(/^c[1-9A-HJ-NP-Za-km-z]{51}$/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy key" })).toBeVisible();
  await deposit(page);
  await page.goto("/activity/");
  await expect(page.locator("#list")).toContainText("No transfer yet");
  await expect(page.locator("#list")).toContainText("once something has");
});

/* The networks with a vault. */

const THERE = {
  eth: "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
  sol: "4Nd1mBQtrMJVYVfKf2PJy9NZUZdTAsp7D4xWLs4gDB4T",
  strk: `0x04${"a3f4".repeat(16).slice(2)}`,
};
const VAULTS = ["eth", "sol", "strk"] as const;

async function startVaultDeposit(page: Page, asset: string) {
  await page.goto(`/transfer/?asset=${asset}`);
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await expect(page.locator("#back")).toBeHidden();
  await page.getByLabel("You send").fill("50");
  if (asset === "eth") await page.getByLabel("You send").fill("0.01");
  if (asset === "sol") await page.getByLabel("You send").fill("0.5");
  await page.getByLabel("Recipient on Stellar").fill(USER);
  await page
    .getByLabel(/^Your (Ethereum|Solana|Starknet) address/)
    .fill(THERE[asset as keyof typeof THERE]);
  await submit(page);
}

async function startVaultWithdrawal(page: Page, asset: keyof typeof THERE) {
  await page.goto(`/withdraw/?asset=${asset}`);
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page
    .getByRole("button", { name: "Connect your Stellar wallet" })
    .click();
  await expect(page.locator("#sender")).toContainText("You have");
  await page
    .getByLabel("You send")
    .fill(asset === "strk" ? "50" : asset === "sol" ? "0.05" : "0.01");
  await page.getByLabel(/^Recipient on/).fill(THERE[asset]);
  await page.getByRole("button", { name: "Check and continue" }).click();
}

for (const asset of VAULTS) {
  test(`${asset}: a deposit keeps a way back of its own`, async ({
    page,
    request,
  }) => {
    const errors = watch(page);
    await startVaultDeposit(page, asset);
    await expect(page.locator("#address")).toBeVisible();
    await expect(page.locator("#view")).toContainText("your refund address");
    await expect(recoveryButton(page)).toHaveCount(0);
    const back = page.locator("details.take-back");
    await back.locator("summary").click();
    await expect(back).toContainText("From your refund address");
    await expect(back).toContainText(THERE[asset]);
    const file = page.waitForEvent("download");
    await page.getByRole("button", { name: "Save the way back" }).click();
    const saved = JSON.parse(
      await readFile(await (await file).path(), "utf8"),
    ) as Record<string, string>;
    expect(saved["asset"]).toBe(asset);
    expect(saved["address"]).toBe(THERE[asset]);
    expect(saved["inner"]).toMatch(/^[0-9a-f]{64}$/);

    // Once the vault has the coins there is nothing left to take back.
    const id = new URL(page.url()).searchParams.get("id")!;
    await control(request, "advance", {
      id,
      change: { status: "settling" },
    });
    await page.reload();
    await expect(page.locator("#view h1")).toContainText("Issuing");
    await expect(page.locator("details.take-back")).toHaveCount(0);
    expect(errors).toEqual([]);
  });

  test(`${asset}: a withdrawal is checked and signed`, async ({ page }) => {
    const errors = watch(page);
    await varial(page);
    await startVaultWithdrawal(page, asset);
    const panel = page.getByRole("group", { name: "You are about to sign" });
    await expect(panel).toContainText("gateway.withdraw");
    await sign(page);
    await expect(page.locator("#view")).toContainText(
      "You signed and sent it",
      {
        timeout: 20_000,
      },
    );
    expect(errors).toEqual([]);
  });

  for (const fault of [
    "wrong_address",
    "wrong_amount",
    "wrong_refund",
    "wrong_memo",
    "other_vault",
  ] as const) {
    test(`${asset} deposit refused: ${fault}`, async ({ page, request }) => {
      await control(
        request,
        "faults",
        fault === "other_vault" ? { other_vault: true } : { create: fault },
      );
      await startVaultDeposit(page, asset);
      await expect(page.locator("#form-problem")).not.toBeEmpty({
        timeout: 20_000,
      });
      await expect(page).toHaveURL(`/transfer/?asset=${asset}`);
      await expect(page.locator("#address")).toHaveCount(0);
    });
  }

  for (const fault of [
    "wrong_contract",
    "wrong_recipient",
    "wrong_function",
    "wrong_call",
  ] as const) {
    test(`${asset} withdrawal never offered: ${fault}`, async ({
      page,
      request,
    }) => {
      await control(request, "faults", { create: fault });
      await varial(page);
      await startVaultWithdrawal(page, asset);
      await expect(page.locator("#form-problem")).not.toBeEmpty({
        timeout: 20_000,
      });
      await expect(page).toHaveURL(`/withdraw/?asset=${asset}`);
      await expect(
        page.getByRole("button", { name: "Sign in my wallet" }),
      ).toHaveCount(0);
    });
  }
}

test("a memo is asked only of somebody who needs it", async ({ page }) => {
  await page.goto("/transfer/?asset=sol");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await expect(page.getByLabel("Memo")).toBeHidden();
  await page.getByRole("button", { name: /asks for a memo/ }).click();
  await page.getByLabel("You send").fill("0.5");
  await page.getByLabel("Recipient on Stellar").fill(USER);
  await page
    .getByLabel(/^Your (Ethereum|Solana|Starknet) address/)
    .fill(THERE.sol);
  await page.getByLabel("Memo").fill("12x");
  await expect(page.locator("#memo-check")).toContainText("digits only");
  await page.getByLabel("Memo").fill("1234567");
  await submit(page);
  await expect(page.locator("#view")).toContainText("memo 1234567");
});

test("a refund address is asked for, and of the right network", async ({
  page,
}) => {
  await page.goto("/transfer/?asset=eth");
  await expect(page.locator("#amt-limits")).toContainText("per transfer");
  await page.getByLabel("You send").fill("0.01");
  await page.getByLabel("Recipient on Stellar").fill(USER);
  await submit(page);
  await expect(page.locator("#refund-check")).toContainText("for the way back");
  await page
    .getByLabel(/^Your (Ethereum|Solana|Starknet) address/)
    .fill(THERE.sol);
  await expect(page.locator("#refund-check")).toContainText("Ethereum address");
  await expect(page).toHaveURL("/transfer/?asset=eth");
});

test("an announced fee and a change of keys are told", async ({
  page,
  request,
}) => {
  await control(request, "faults", {
    fee_rise: true,
    keys_pending: "recovery",
  });
  await page.goto("/transfer/?asset=eth");
  await expect(page.locator("#fee")).toContainText("From ");
  await page.goto("/");
  await expect(page.locator('#state [data-asset="eth"]')).toContainText(
    "recovery holders",
  );
  await page.goto("/transparency/");
  await page.locator('[data-pick="eth"]').click();
  await expect(page.locator('[data-keys="eth"]')).toContainText(
    "recovery holders",
  );
});
