// XLM on Thruput: the two calls a person signs, and what becomes of them.
import type { Amount } from "toketoke";

import { settings } from "../lib/config.ts";
import {
  byId,
  type Child,
  copyButton,
  fill,
  h,
  link,
  note,
  rows,
  say,
  task,
} from "../lib/dom.ts";
import { fixed, short, when } from "../lib/format.ts";
import { look } from "../lib/landing.ts";
import { txUrl } from "../lib/links.ts";
import { live, type Reading, unavailable } from "../lib/live.ts";
import { signPanel } from "../lib/sign-panel.ts";
import { keep, pending } from "../lib/store.ts";
import { THRUPUT } from "../lib/thruput/pinned.ts";
import {
  burnSteps,
  fee,
  holdText,
  lockSteps,
  type Step,
  XLM,
} from "../lib/thruput/rules.ts";
import {
  type Burn,
  differs,
  type Direction,
  type Lock,
  Missing,
  type Overview,
  overview,
  readBurn,
  readLock,
} from "../lib/thruput/server.ts";
import type { WalletAccount, WalletProvider } from "../lib/thruput/wallet.ts";
import { readAmount, stellarProblem } from "../lib/validate.ts";
import { connectWallet, walletAddress } from "../lib/wallet.ts";

const pinned = THRUPUT!;
const ZERO = "0".repeat(64);
const STELLAR = "https://stellar.expert/explorer/testnet";
const query = new URLSearchParams(location.search);
// Loaded when first needed: they bring the SDKs of the two chains.
const thruputWallet = () => import("../lib/thruput/wallet.ts");
const stellarSide = () => import("../lib/thruput/stellar.ts");

const xlm = (units: bigint) => fixed(XLM(units));
/** Thruput's coin has seven decimals and no name. */
const native = (units: bigint) =>
  `${fixed({ units, decimals: 7 })} of Thruput's native coin`;
const coins = (a: Amount) => fixed(a);
const stellarAccount = (address: string) =>
  `${STELLAR}/${address.startsWith("C") ? "contract" : "account"}/${address}`;
const thruputLink = (kind: "tx" | "address", id: string): string | null =>
  pinned.explorer ? `${pinned.explorer}/${kind}/${id}` : null;
const full = (value: string, label: string): Child => [
  h("span", { class: "mono break" }, value),
  " ",
  copyButton(value, label),
];

/** As last read. Null until then, and while the server cannot be reached. */
let served: Overview | null = null;
/** The server names other contracts than the page was built with. */
let wrong = false;

// ---------------------------------------------------------------- the two forms

const back = query.get("to") === "stellar";
const input = (id: string) => byId<HTMLInputElement>(id);
const field = (id: string) => input(id).closest(".field")!;

function problem(id: string, text: string): void {
  byId(`${id}-note`).textContent = text;
  field(id).classList.toggle("bad", !!text);
  input(id).setAttribute("aria-invalid", String(!!text));
}

/** Why nothing should be signed now, or an empty string. */
function closed(direction: "toThruput" | "toStellar"): string {
  if (wrong)
    return "The server names other contracts than this page was built with. Nothing can be signed here until that is cleared up.";
  const d: Direction | undefined = served?.[direction];
  if (d?.status === "stopped")
    return `This direction is stopped for now${d.until ? `, at the latest until ${when(d.until)}` : ""}.`;
  // A lock that the escrow refuses moves nothing. A burn that nobody can pay stays burned.
  if (direction === "toStellar" && d?.status !== "open")
    return "It cannot be read right now whether Stellar would pay. Burning waits until it can.";
  return "";
}

const amountOf = (id: string): bigint | string => {
  const read = readAmount(input(id).value, 7, "XLM");
  return typeof read === "string" ? read : read.units;
};

const least = (direction: "toThruput" | "toStellar") =>
  served?.[direction].minimumFee.units ??
  BigInt(
    direction === "toThruput" ? pinned.rules.feeMinOut : pinned.rules.feeMinIn,
  );

/** The amount with its fee, if it can be sent. Says what is wrong with it otherwise. */
function terms(
  form: "lock" | "burn",
): { units: bigint; fee: bigint; gets: bigint } | null {
  const direction = form === "lock" ? "toThruput" : "toStellar";
  const id = `${form}-amount`;
  const ppm = BigInt(pinned.rules.feePpm);
  const minimum = BigInt(pinned.rules.minimum);
  const maximum = BigInt(pinned.rules.maximum);
  const smallest = least(direction);
  const units = input(id).value.trim() ? amountOf(id) : "";
  const kept = typeof units === "bigint" ? fee(units, smallest, ppm) : 0n;
  let wrongAmount = typeof units === "string" ? units : "";
  if (typeof units === "bigint") {
    // A lock has to arrive with the minimum, a burn has to be it.
    if (form === "lock" && units < minimum + kept)
      wrongAmount = `Lock at least ${xlm(minimum + kept)} XLM: the smallest transfer and its fee.`;
    else if (form === "lock" && units - kept > maximum)
      wrongAmount = `The largest transfer is ${xlm(maximum)} XLM after the fee.`;
    else if (form === "burn" && units < minimum)
      wrongAmount = `The smallest transfer is ${xlm(minimum)} tkXLM.`;
    else if (form === "burn" && units > maximum)
      wrongAmount = `The largest transfer is ${xlm(maximum)} tkXLM.`;
    // Above the ceiling the escrow refuses a lock.
    else if (form === "lock" && served && units - kept > served.room)
      wrongAmount =
        served.room > 0n
          ? `The escrow takes only ${xlm(served.room)} XLM more, after the fee: as much tkXLM as may exist is nearly locked.`
          : "The escrow is full: as much XLM is locked as may be.";
    if (smallest > BigInt(pinned.rules.feeCeiling))
      wrongAmount =
        "The server names a fee above what the escrow may ever keep. Nothing can be signed.";
  }
  problem(id, wrongAmount);
  const good = typeof units === "bigint" && !wrongAmount;
  const gets = good ? units - kept : 0n;
  byId(`${form}-gets`).textContent = good
    ? `${xlm(gets)} ${form === "lock" ? "tkXLM" : "XLM"}`
    : "enter an amount";
  byId(`${form}-fee`).textContent = good
    ? `${xlm(kept)} XLM`
    : `${Number(ppm) / 10_000}%, at least ${xlm(smallest)} XLM`;
  const d = served?.[direction];
  byId(`${form}-limits`).textContent =
    `${xlm(minimum)} to ${xlm(maximum)} per transfer.` +
    (good && d && gets > d.available.units
      ? ` Only ${coins(d.available)} can go through right now: the rest waits and is not lost.`
      : "");
  return good ? { units, fee: kept, gets } : null;
}

/** What was typed changed, so what was about to be signed is no longer it. */
function unsign(form: "lock" | "burn"): void {
  fill(byId(`${form}-sign`));
  fill(byId(`${form}-problem`));
  byId(`${form}-go`).hidden = false;
}

function offer(form: "lock" | "burn"): void {
  const why = closed(form === "lock" ? "toThruput" : "toStellar");
  byId<HTMLButtonElement>(`${form}-go`).disabled = !!why;
  fill(
    byId(`${form}-problem`),
    why ? note("warn", "alert", h("p", {}, why)) : null,
  );
  if (why) fill(byId(`${form}-sign`));
}

const bad = (form: "lock" | "burn", text: string) =>
  fill(byId(`${form}-problem`), note("bad", "stop", h("p", {}, text)));

// ---------------------------------------------------------------- to Thruput

async function thruputRecipient(): Promise<Uint8Array | null> {
  const value = input("lock-to").value.trim();
  if (!value) {
    problem("lock-to", "");
    return null;
  }
  const { accountBytes, hexOf } = await thruputWallet();
  const bytes = accountBytes(value);
  const why = /^[GC][A-Z2-7]{55}$/.test(value)
    ? "This is a Stellar address. Enter an account on Thruput."
    : !bytes
      ? "This is not a Thruput address, or it has a typing mistake."
      : hexOf(bytes) === ZERO || hexOf(bytes) === pinned.bridge
        ? "Nothing can be received by this address."
        : "";
  problem("lock-to", why);
  return why ? null : bytes;
}

async function reviewLock(): Promise<void> {
  unsign("lock");
  const amount = terms("lock");
  if (!amount) {
    if (!input("lock-amount").value.trim())
      problem("lock-amount", "Enter an amount.");
    return input("lock-amount").focus();
  }
  const recipient = await thruputRecipient();
  if (!recipient) {
    if (!input("lock-to").value.trim())
      problem("lock-to", "Enter the account on Thruput.");
    return input("lock-to").focus();
  }
  const owner = walletAddress() ?? (await connectWallet());
  const { lockCall } = await stellarSide();
  const call = await lockCall({
    owner,
    units: amount.units,
    recipient,
    maxFee: amount.fee,
  });
  byId("lock-go").hidden = true;
  fill(
    byId("lock-sign"),
    signPanel({
      title: "You sign lock on the escrow",
      what: [
        ["From", owner],
        ["Escrow contract", pinned.escrow],
        ["You lock", `${xlm(amount.units)} XLM`],
        ["Recipient on Thruput", input("lock-to").value.trim()],
        ["It receives", `${xlm(amount.gets)} tkXLM`],
        ["Fee, at most", `${xlm(amount.fee)} XLM`],
      ],
      button: "Sign with your Stellar wallet",
      sign: async () => {
        const { invoke } = await import("../lib/tx.ts");
        const name = `lock:${call.id}`;
        try {
          await invoke(owner, pinned.escrow, "lock", call.args, (p) =>
            keep(name, p),
          );
        } catch (error) {
          // The escrow's `TooMuch`.
          if (String(error).includes("Error(Contract, #514)"))
            throw new Error(
              "The escrow is full: this lock would take it above all the tkXLM that may ever exist on Thruput. Lock less, or wait until somebody burns. Nothing moved.",
              { cause: error },
            );
          throw error;
        }
        location.assign(`/thruput/?lock=${call.id}`);
      },
    }),
  );
  byId("lock-sign").querySelector("button:not([data-copy])")?.scrollIntoView({
    block: "nearest",
  });
}

// ---------------------------------------------------------------- back to Stellar

let provider: WalletProvider | null = null;
let account: WalletAccount | null = null;

const WALLETS: [string, string][] = [
  ["Thruput Wallet", "https://github.com/thruputchain/thruput-wallet"],
  ["Thruput Varial", "https://github.com/thruputchain/thruput-varial"],
];

function showAccounts(
  accounts: readonly WalletAccount[],
  name: string,
  slot: string,
): void {
  const chosen = (address: string) => {
    account = accounts.find((a) => a.address === address)!;
    unsign("burn");
  };
  chosen(accounts[0]!.address);
  const select = h(
    "select",
    {
      id: `${slot}-account`,
      class: "mono",
      "aria-label": "Account in the Thruput wallet",
      onchange: (e) => chosen((e.target as HTMLSelectElement).value),
    },
    accounts.map((a) =>
      h("option", { value: a.address }, short(a.address, 10)),
    ),
  );
  fill(
    byId(slot),
    h("p", { class: "small" }, `Connected: ${name}`),
    accounts.length > 1 ? select : full(account!.address, "Copy address"),
  );
}

/** A button for each Thruput wallet the browser has. `use` gets its accounts. */
async function wallets(
  slot: string,
  use: (
    accounts: readonly WalletAccount[],
    from: WalletProvider,
  ) => void | Promise<void>,
): Promise<void> {
  const { connect, discover, HELD_FOR_GAS } = await thruputWallet();
  const gas = document.getElementById("burn-coins-amount");
  if (gas) gas.textContent = `at least ${native(HELD_FOR_GAS)}`;
  const list = h("div", { class: "th-wallets" });
  const failed = h("div", { role: "alert" });
  const none = h(
    "p",
    { class: "hint soft" },
    "No Thruput wallet found in this browser. ",
    link(WALLETS[0]![1], WALLETS[0]![0]),
    " and ",
    link(WALLETS[1]![1], WALLETS[1]![0]),
    " are browser extensions you install from their releases. Set the wallet to Futurenet, then reload this page.",
  );
  fill(byId(slot), list, none, failed);
  discover((found) => {
    none.remove();
    const button = h(
      "button",
      { type: "button", class: "btn slim line" },
      `Connect ${found.info.name}`,
    );
    button.addEventListener(
      "click",
      task(async () => {
        button.disabled = true;
        fill(failed);
        try {
          await use(await connect(found, pinned), found);
        } catch (error) {
          fill(
            failed,
            note(
              "bad",
              "stop",
              h(
                "p",
                {},
                error instanceof Error
                  ? error.message
                  : "The wallet did not connect.",
              ),
            ),
          );
        }
        button.disabled = false;
      }),
    );
    list.append(button);
  });
}

/** The address, checked down to whether it exists. Empty on any problem. */
async function stellarRecipient(): Promise<string> {
  const value = input("burn-to").value.trim();
  const ours = [
    pinned.escrow,
    pinned.token,
    pinned.operators,
    pinned.cosigners,
  ];
  let why = !value
    ? ""
    : ours.includes(value)
      ? "This is one of the bridge's own contracts. What is sent there is lost."
      : stellarProblem(value);
  if (value && !why) {
    try {
      const { exists } = await stellarSide();
      if (!(await exists(value)))
        why = value.startsWith("G")
          ? "This account does not exist on Stellar yet. Fund it first: a payment burned towards it would wait."
          : "No contract has this address on Stellar.";
    } catch {
      why =
        "It cannot be checked right now whether this address exists on Stellar. Try again.";
    }
  }
  if (input("burn-to").value.trim() !== value) return "";
  problem("burn-to", why);
  return why ? "" : value;
}

async function reviewBurn(): Promise<void> {
  unsign("burn");
  if (closed("toStellar")) return offer("burn");
  if (!provider || !account)
    return void bad("burn", "Connect a Thruput wallet first.");
  const amount = terms("burn");
  if (!amount) {
    if (!input("burn-amount").value.trim())
      problem("burn-amount", "Enter an amount.");
    return input("burn-amount").focus();
  }
  const recipient = await stellarRecipient();
  if (!recipient) {
    if (!input("burn-to").value.trim())
      problem("burn-to", "Enter the recipient on Stellar.");
    return input("burn-to").focus();
  }
  if (!input("burn-agree").checked) {
    bad("burn", "Tick the box to say that you know a burn cannot be undone.");
    return input("burn-agree").focus();
  }
  const from = { provider, account };
  // Both were loaded before: one with the wallet, the other to check the recipient.
  const [{ burnCall }, { burnRecipient }] = await Promise.all([
    thruputWallet(),
    stellarSide(),
  ]);
  const call = burnCall(pinned, amount.units, burnRecipient(recipient));
  byId("burn-go").hidden = true;
  fill(
    byId("burn-sign"),
    signPanel({
      title: "You sign burn on the token",
      what: [
        ["From", from.account.address],
        ["Token on Thruput", pinned.bridgeAddress],
        ["You burn", `${xlm(amount.units)} tkXLM`],
        ["Recipient on Stellar", recipient],
        ["It receives, about", `${xlm(amount.gets)} XLM`],
        ["Storage on Thruput", native(BigInt(pinned.storage))],
      ],
      button: "Burn with your Thruput wallet",
      other: {
        waiting: "Waiting for your wallet and for Thruput…",
        help: "Your Thruput wallet shows three calls before you approve them. It has to be set to the network of this page. Thruput Wallet 0.1.1 reads a newer format of contracts than Futurenet takes, so it calls the second one “Unknown call”. What it shows there has to be the same as here:",
        shown: [
          ["Selector", call.selector],
          ["Calldata", call.calldata],
        ],
      },
      sign: async () => {
        const [{ burn, BurnFailed }, { burnRecipient, exists }] =
          await Promise.all([thruputWallet(), stellarSide()]);
        if (!(await exists(recipient)))
          throw new Error(
            "The recipient no longer exists on Stellar. Nothing was burned.",
          );
        let hash = "";
        try {
          const made = await burn({
            pinned,
            ...from,
            units: amount.units,
            recipient: burnRecipient(recipient),
            onSigned: (signed) => {
              hash = signed;
              // The address bar keeps it before anything is sent.
              history.replaceState(null, "", `/thruput/?tx=${signed}`);
            },
          });
          keep(`burn:${made.number}`, { hash: made.hash, until: 0 });
          location.assign(`/thruput/?burn=${made.number}`);
        } catch (error) {
          if (error instanceof BurnFailed && !error.open) {
            history.replaceState(null, "", "/thruput/?to=stellar");
            throw error;
          }
          if (!hash) throw error;
          location.assign(`/thruput/?tx=${hash}`);
        }
      },
    }),
  );
}

// ---------------------------------------------------------------- following

const track = (steps: Step[]) => {
  const now = steps.findIndex((s) => s.at === "now");
  return h(
    "div",
    { class: "way" },
    now < 0
      ? null
      : h("p", { class: "label soft" }, `Step ${now + 1} of ${steps.length}`),
    h(
      "ol",
      { class: "track" },
      steps.map((s) =>
        h(
          "li",
          { class: s.at, "aria-current": s.at === "now" ? "step" : null },
          h(
            "p",
            { class: "label" },
            s.name,
            h(
              "span",
              {},
              s.at === "done" ? "done" : s.at === "now" ? "now" : "to come",
            ),
          ),
          h("p", { class: "small soft" }, s.text),
        ),
      ),
    ),
  );
};

let shown = "";
function view(key: string, heading: string, ...content: Child[]): void {
  if (key === shown) return;
  shown = key;
  fill(
    byId("view"),
    h("h2", {}, heading),
    content,
    h("p", { class: "mt" }, h("a", { href: "/thruput/" }, "Make another")),
  );
  say(heading);
}

const external = (href: string | null, text: string): Child =>
  href ? h("li", {}, link(href, text)) : null;
const links = (...items: Child[]) => h("ul", { class: "th-links" }, items);

function showLock(
  id: string,
  { value, error }: Reading<Lock | null>,
  landing: string,
): void {
  const sent = pending(`lock:${id}`);
  const stellarTx = value?.transaction
    ? txUrl(value.transaction.chain, value.transaction.hash)
    : sent
      ? `${STELLAR}/tx/${sent.hash}`
      : null;
  if (!value) {
    if (error && !(error instanceof Missing)) return;
    if (landing === "failed" || landing === "expired")
      return view(
        landing,
        "The lock did not happen",
        h("p", {}, "Stellar did not apply the transaction. Nothing moved."),
        links(external(stellarTx, "The transaction on Stellar")),
      );
    const locked = landing === "landed";
    return view(
      `new:${landing}`,
      locked
        ? "Locked. Waiting for the server to read it"
        : sent
          ? "Waiting for Stellar"
          : "The server does not know this lock",
      sent
        ? track(lockSteps(null, locked))
        : h(
            "p",
            {},
            "A new one shows up a moment after Stellar has it. Check that the id is complete.",
          ),
      rows([["Lock id", full(id, "Copy lock id")]], "plain"),
      links(external(stellarTx, "The transaction on Stellar")),
    );
  }
  const done = value.status === "completed";
  view(
    value.status,
    done
      ? `${coins(value.received)} tkXLM arrived on Thruput`
      : "On the way to Thruput",
    track(lockSteps(value, true)),
    rows(
      [
        ["Lock id", full(id, "Copy lock id")],
        ["From", full(value.sender, "Copy sender")],
        ["Recipient on Thruput", full(value.recipient, "Copy recipient")],
        ["Locked", `${coins(value.sent)} XLM`],
        ["Fee", `${coins(value.fee)} XLM`],
        [done ? "Received" : "To receive", `${coins(value.received)} tkXLM`],
        ["Made", when(value.createdAt)],
      ],
      "plain",
    ),
    links(
      external(stellarTx, "The lock on Stellar"),
      external(
        thruputLink("address", value.recipient),
        "The recipient on Thruput",
      ),
    ),
  );
}

function showBurn(
  number: string,
  { value, error }: Reading<Burn | null>,
): void {
  const own = pending(`burn:${number}`);
  const burnTx = own
    ? external(thruputLink("tx", own.hash), "The burn on Thruput")
    : null;
  if (!value) {
    if (error && !(error instanceof Missing)) return;
    return view(
      own ? "unread" : "unknown",
      own
        ? "Burned. Waiting for the server to read it"
        : "The server does not know this burn",
      own
        ? track(burnSteps(null, true))
        : h("p", {}, "A new one shows up after a moment. Check the number."),
      rows([["Burn number", number]], "plain"),
      links(burnTx),
    );
  }
  const done = value.status === "completed";
  const until = served?.toStellar.until;
  view(
    `${value.status}:${value.reason}:${until}`,
    done
      ? `${value.received ? coins(value.received) : coins(value.sent)} XLM paid on Stellar`
      : value.status === "on_hold"
        ? "On hold: it is not paid yet"
        : "On the way back to Stellar",
    value.status === "on_hold"
      ? note(
          "warn",
          "clock",
          h("p", {}, holdText(value.reason, until ? when(until) : null)),
        )
      : null,
    track(burnSteps(value, true)),
    rows(
      [
        ["Burn number", number],
        ["From, on Thruput", full(value.sender, "Copy sender")],
        ["Recipient on Stellar", full(value.recipient, "Copy recipient")],
        ["Burned", `${coins(value.sent)} tkXLM`],
        ["Fee", value.fee ? `${coins(value.fee)} XLM` : "not yet known"],
        [
          "Received",
          value.received && done ? `${coins(value.received)} XLM` : "not yet",
        ],
        ["Burned at", when(value.createdAt)],
      ],
      "plain",
    ),
    links(
      value.transaction
        ? external(
            txUrl(value.transaction.chain, value.transaction.hash),
            "The payment on Stellar",
          )
        : external(stellarAccount(value.recipient), "The recipient on Stellar"),
      burnTx ??
        external(thruputLink("address", value.sender), "The sender on Thruput"),
    ),
  );
}

function follow(): boolean {
  const lock = query.get("lock");
  const number = query.get("burn");
  const tx = query.get("tx");
  if (!lock && !number && !tx) return false;
  byId("make").hidden = true;
  byId("follow").hidden = false;
  if (lock && /^[0-9a-f]{64}$/.test(lock)) {
    let landing = "waiting";
    let latest: Reading<Lock | null> | null = null;
    live(
      async () => {
        const sent = pending(`lock:${lock}`);
        if (sent)
          landing = sent.landed ? "landed" : await look(sent, settings().rpc);
        try {
          return await readLock(lock);
        } catch (error) {
          if (error instanceof Missing) return null;
          throw error;
        }
      },
      (reading) => {
        latest = reading;
        fill(byId("stale"), unavailable(reading, "The server is"));
        showLock(lock, latest, landing);
      },
      10_000,
    );
  } else if (number && /^\d{1,15}$/.test(number)) {
    live(
      async () => {
        try {
          return await readBurn(number);
        } catch (error) {
          if (error instanceof Missing) return null;
          throw error;
        }
      },
      (reading) => {
        fill(byId("stale"), unavailable(reading, "The server is"));
        showBurn(number, reading);
      },
      10_000,
    );
  } else if (tx && /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(tx)) {
    const explorer = links(
      external(thruputLink("tx", tx), "The transaction on Thruput"),
    );
    view(
      "sent",
      "Reading your burn on Thruput",
      track(burnSteps(null, false)),
      explorer,
    );
    void thruputWallet().then(async ({ burnNumber, BurnFailed }) => {
      try {
        const found = await burnNumber(pinned, tx);
        keep(`burn:${found}`, { hash: tx, until: 0 });
        location.replace(`/thruput/?burn=${found}`);
      } catch (error) {
        if (error instanceof BurnFailed)
          return view(
            "failed",
            "Nothing was burned",
            h("p", {}, error.message),
            explorer,
          );
        view(
          "unknown-tx",
          "It is not known yet whether the burn happened",
          h(
            "p",
            {},
            "Do not burn again until you know. Look at the transaction on Thruput's explorer, or reload this page in a moment.",
          ),
          explorer,
        );
      }
    });
  } else {
    view("bad", "This is not a lock id, a burn number or a transaction");
  }
  return true;
}

// ---------------------------------------------------------------- the page

/** The server does not serve it: then there is no such page. */
function absent(): void {
  for (const a of document.querySelectorAll('nav a[href="/thruput/"]'))
    a.remove();
  document.title = "Page not found | toketoke";
  fill(
    byId("thruput"),
    h("h1", {}, "Page not found"),
    h("p", {}, h("a", { href: "/" }, "Go to the start page")),
  );
}

function refresh(): void {
  if (back) {
    terms("burn");
    offer("burn");
  } else {
    terms("lock");
    offer("lock");
  }
}

function start(): void {
  fill(
    byId("contracts"),
    (
      [
        [
          "Escrow on Stellar",
          pinned.escrow,
          `${STELLAR}/contract/${pinned.escrow}`,
        ],
        [
          "Token on Thruput",
          pinned.bridgeAddress,
          thruputLink("address", pinned.bridgeAddress),
        ],
      ] as const
    ).map(([name, id, href]) => [
      h("dt", {}, name),
      h(
        "dd",
        { class: "mono break" },
        link(href, short(id, 8)),
        " ",
        copyButton(id, "Copy"),
      ),
    ]),
  );
  byId("find").addEventListener("submit", (event) => {
    event.preventDefault();
    const what = input("find-what").value.trim().toLowerCase();
    if (/^[0-9a-f]{64}$/.test(what))
      return location.assign(`/thruput/?lock=${what}`);
    if (/^\d{1,15}$/.test(what))
      return location.assign(`/thruput/?burn=${what}`);
    problem(
      "find-what",
      "A lock id is 64 characters of 0 to 9 and a to f. A burn number is digits only.",
    );
  });

  if (follow()) return;

  byId(back ? "tab-to" : "tab-back").removeAttribute("aria-current");
  byId(back ? "tab-back" : "tab-to").setAttribute("aria-current", "page");
  byId("lock").hidden = back;
  byId("burn").hidden = !back;
  byId("next-to").hidden = back;
  byId("next-back").hidden = !back;

  const form = back ? "burn" : "lock";
  input(`${form}-amount`).addEventListener("input", () => {
    unsign(form);
    terms(form);
    offer(form);
  });
  input(`${form}-to`).addEventListener("input", () => {
    unsign(form);
    offer(form);
    problem(`${form}-to`, "");
  });
  input(`${form}-to`).addEventListener(
    "change",
    task(async () => {
      await (back ? stellarRecipient() : thruputRecipient());
    }),
  );
  byId(form).addEventListener(
    "submit",
    task(async (event: Event) => {
      event.preventDefault();
      try {
        await (back ? reviewBurn() : reviewLock());
      } catch (error) {
        unsign(form);
        bad(
          form,
          error instanceof Error
            ? error.message
            : "It did not work. Nothing moved.",
        );
      }
    }),
  );

  if (back) {
    input("burn-agree").addEventListener("change", () => unsign("burn"));
    byId("burn-use-wallet").addEventListener(
      "click",
      task(async () => {
        try {
          input("burn-to").value = walletAddress() ?? (await connectWallet());
          unsign("burn");
          await stellarRecipient();
        } catch (error) {
          problem(
            "burn-to",
            error instanceof Error
              ? error.message
              : "The wallet did not connect.",
          );
        }
      }),
    );
    void wallets("burn-wallet", (accounts, from) => {
      provider = from;
      showAccounts(accounts, from.info.name, "burn-wallet");
      from.on("change", () => {
        provider = account = null;
        unsign("burn");
        void wallets("burn-wallet", (a, f) => {
          provider = f;
          showAccounts(a, f.info.name, "burn-wallet");
        });
      });
    });
  } else {
    // Only on request: it brings the Thruput client, which a lock does not need.
    const ask = h(
      "button",
      { type: "button", class: "copy" },
      "Use my Thruput wallet's account",
    );
    fill(byId("lock-wallet"), h("p", { class: "hint soft" }, ask));
    ask.addEventListener(
      "click",
      task(async () => {
        await wallets("lock-wallet", (accounts) => {
          input("lock-to").value = accounts[0]!.address;
          problem("lock-to", "");
          unsign("lock");
          say("Address filled in");
        });
      }),
    );
  }
}

start();
live(
  async () => {
    try {
      return await overview();
    } catch (error) {
      if (error instanceof Missing) return null;
      throw error;
    }
  },
  ({ value, failingSince, at }) => {
    if (at && !value && !failingSince) return absent();
    served = failingSince ? null : value;
    wrong = !!value && differs(pinned, value);
    fill(
      byId("server-note"),
      wrong
        ? note(
            "bad",
            "stop",
            h(
              "p",
              {},
              h("strong", {}, "Do not sign anything here. "),
              "The server names other contracts than this page was built with.",
            ),
          )
        : failingSince
          ? note(
              "warn",
              "alert",
              h(
                "p",
                {},
                "The server cannot be reached, so limits and stops are not known. A lock does not need it. Burning waits until it answers.",
              ),
            )
          : null,
    );
    if (!document.getElementById("make")?.hidden) {
      const signing = byId(back ? "burn-sign" : "lock-sign").childElementCount;
      // What is about to be signed stays as long as it may be signed.
      if (!signing) refresh();
      else if (closed(back ? "toStellar" : "toThruput"))
        offer(back ? "burn" : "lock");
    }
  },
  20_000,
);
