// The form of both directions.
import {
  type Amount,
  ApiError,
  chains,
  type CreatedTransfer,
  type Route,
  type TransferRequest,
} from "toketoke";

import { type Account, readAccount } from "../lib/account.ts";
import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import {
  amount as bigAmount,
  byId,
  copyButton,
  download,
  fill,
  h,
  link,
  note,
  rows,
  say,
  task,
} from "../lib/dom.ts";
import {
  btc,
  clock,
  count,
  fixed,
  percent,
  short,
  span,
} from "../lib/format.ts";
import { look } from "../lib/landing.ts";
import { txUrl } from "../lib/links.ts";
import { live } from "../lib/live.ts";
import { ADDRESS_PREFIX, BITCOIN, NETWORK } from "../lib/network.ts";
import { problemText } from "../lib/problem.ts";
import { rescueFile, rescueKey } from "../lib/rescue.ts";
import { signPanel } from "../lib/sign-panel.ts";
import { reasonText } from "../lib/states.ts";
import { keep, pending, save } from "../lib/store.ts";
import { DISAGREES, disagrees, pinned } from "../lib/token.ts";
import {
  bitcoinProblem,
  looksSecret,
  readAmount,
  stellarProblem,
} from "../lib/validate.ts";
import { connectWallet, walletAddress } from "../lib/wallet.ts";

const form = byId<HTMLFormElement>("transfer");
const out = form.dataset.direction === "withdrawal";
const unit = out ? "tkBTC" : "BTC";
const gotUnit = out ? "BTC" : "tkBTC";
const decimals = out ? 7 : 8;
const [source, destination] = out
  ? [chains.stellarTestnet, BITCOIN]
  : [BITCOIN, chains.stellarTestnet];

const amountInput = byId<HTMLInputElement>("amt");
const toInput = byId<HTMLInputElement>("to");
const backInput = out ? null : byId<HTMLInputElement>("back");
const go = byId<HTMLButtonElement>("go");
const goNote = byId("go-note");
const goText = goNote.textContent;

let route: Route | null = null;
let routeStaleSince: number | null = null;
/** tkBTC as this site was built for it. */
const token = pinned();
const rules = settings().vault;
let checking = 0;
let lastChecked: string | null = null;
let quoting = 0;
/** Set while a rescue key exists whose file has not been saved. */
let rescueUnsaved = false;

const wrong = (text: string) => note("bad", "stop", h("p", {}, text));

/* amount and quote */

function amountValue(): Amount | string | null {
  const text = amountInput.value;
  if (!text.trim()) return null;
  return readAmount(text, decimals, unit, route ?? undefined);
}

function showAmount(): void {
  const value = amountValue();
  const problem = typeof value === "string" ? value : "";
  amountInput.setAttribute("aria-invalid", String(!!problem));
  byId("amount-box").classList.toggle("bad", !!problem);
  byId("amt-note").textContent = problem;
  amountInput
    .closest<HTMLElement>(".amt")
    ?.style.setProperty(
      "--chars",
      String(Math.max(10, amountInput.value.length)),
    );
  void quote(value);
}

async function quote(value: Amount | string | null): Promise<void> {
  const mine = ++quoting;
  const gets = byId("gets");
  const text = byId("gets-note");
  // Never leave an old quote next to an amount that changed.
  fill(gets);
  text.textContent = "Enter an amount to see the fee and what arrives.";
  showCosts(null);
  if (!value || typeof value === "string") return;
  text.textContent = "Asking what arrives…";
  await new Promise((r) => setTimeout(r, 250));
  if (mine !== quoting) return;
  try {
    const answer = await api().quote({
      asset: "btc",
      source_chain: source,
      destination_chain: destination,
      amount: value,
    });
    if (mine !== quoting) return;
    fill(gets, bigAmount(fixed(answer.receive), gotUnit, true));
    text.textContent = `What you send, less a fee of ${fixed(answer.fee)} ${gotUnit}.`;
    showCosts(answer.fee);
  } catch (error) {
    if (mine !== quoting) return;
    text.textContent =
      error instanceof ApiError
        ? problemText(error)
        : `No quote: the API has not answered since ${clock(Date.now())}.`;
  }
}

function showCosts(fee: Amount | null): void {
  const target = byId("costs");
  if (!route) return;
  const rate = `toketoke, ${percent(route.fee.basis_points)}, at least ${fixed(route.fee.minimum)}`;
  fill(
    target,
    rows([
      [rate, fee ? `${fixed(fee)} ${gotUnit}` : "enter an amount"],
      ["Bitcoin miners", out ? "we pay them" : "your wallet adds its own fee"],
      [
        "Stellar network",
        out ? "a small fee in XLM, from your account" : "we pay it",
      ],
      [
        "Fee taken from the amount",
        fee ? `${fixed(fee)} ${gotUnit}` : "enter an amount",
        "sum",
      ],
    ]),
  );
}

function showRoute(): void {
  const limits = byId("amt-limits");
  const relies = byId("relies");
  if (!route) {
    const text = routeStaleSince
      ? `Limits and fees unavailable since ${clock(routeStaleSince)}.`
      : "Reading the limits…";
    limits.textContent = text;
    fill(relies, h("p", { class: "soft small" }, text));
    fill(byId("costs"), h("p", { class: "soft small" }, text));
    return;
  }
  const paused = route.status === "paused";
  limits.textContent = [
    `${fixed(route.minimum)} to ${fixed(route.maximum)} ${unit} per transfer.`,
    paused ? "" : `${fixed(route.available)} can move right now.`,
    routeStaleSince
      ? `Read before ${clock(routeStaleSince)}, unavailable since.`
      : "",
  ]
    .filter(Boolean)
    .join(" ");
  go.disabled = paused;
  goNote.textContent = paused
    ? "This direction is closed right now. Send nothing."
    : goText;
  fill(
    relies,
    paused
      ? note(
          "warn",
          "alert",
          h(
            "p",
            {},
            h("strong", {}, "This direction is closed right now. "),
            `${reasonText(route.reason, "closed")} Send nothing. `,
            h("a", { href: "/overview/" }, "See the state of everything"),
          ),
        )
      : null,
    rows([
      ["Usually takes", `about ${span(route.estimated_seconds)}`],
      [
        "Bitcoin confirmations waited for",
        String(
          out ? route.destination_confirmations : route.source_confirmations,
        ),
      ],
      [
        out ? "Releases the BTC" : "Holds the BTC",
        `${rules.quorum} of ${rules.operators} operators with ${rules.cosign} of ${rules.cosigners} co-signers`,
      ],
      out
        ? ["Until it is approved", "you can take it back alone", "sum"]
        : ["If it cannot finish", "your return key takes it back", "sum"],
    ]),
  );
}

live(
  () =>
    api().listRoutes({
      asset: "btc",
      direction: out ? "withdrawal" : "deposit",
    }),
  ({ value, failingSince }) => {
    const before = route;
    route = value?.[0] ?? null;
    routeStaleSince = failingSince;
    showRoute();
    // Only a change of limits or fees asks for a new quote.
    const same =
      JSON.stringify(before, (_, v: unknown) => String(v)) ===
      JSON.stringify(route, (_, v: unknown) => String(v));
    if (!same || !before) showAmount();
  },
);

/* recipient */

async function checkTo(): Promise<void> {
  const mine = ++checking;
  const v = toInput.value.trim();
  // Leaving the field fires again with the same text, which must not replace what is offered below it.
  if (v === lastChecked) return;
  lastChecked = v;
  const slot = byId("to-check");
  const field = byId("to-field");
  field.classList.remove("bad", "warn");
  toInput.setAttribute("aria-invalid", "false");
  fill(slot);
  if (!v) return;
  const fail = (text: string) => {
    field.classList.add("bad");
    toInput.setAttribute("aria-invalid", "true");
    fill(slot, wrong(text));
  };
  if (looksSecret(v)) {
    toInput.value = "";
    return fail(
      "That looked like a secret key or a recovery phrase, so we removed it. Never paste one anywhere.",
    );
  }
  const problem = out ? bitcoinProblem(v) : stellarProblem(v);
  if (problem) return fail(problem);
  if (out)
    return fill(
      slot,
      note(
        "",
        "check",
        h(
          "p",
          {},
          `A valid ${NETWORK} address. Check that it is yours: Bitcoin payments cannot be called back.`,
        ),
      ),
    );
  if (v.startsWith("C"))
    return fill(
      slot,
      note(
        "",
        "info",
        h(
          "p",
          {},
          "A contract address. Contracts need nothing added to receive tkBTC.",
        ),
      ),
    );

  fill(
    slot,
    note("", "clock", h("p", {}, "Checking this account on Stellar…")),
  );
  let found: Account;
  try {
    if (!token) throw new Error("no token");
    found = await readAccount(v, token.reference);
  } catch {
    if (mine !== checking) return;
    lastChecked = null;
    return fill(
      slot,
      note(
        "warn",
        "alert",
        h(
          "p",
          {},
          "This account could not be checked right now. Make sure it exists and has added tkBTC.",
        ),
      ),
    );
  }
  if (mine !== checking) return;
  if (found.state === "ready")
    return fill(
      slot,
      note("", "check", h("p", {}, "This account can receive tkBTC.")),
    );
  if (found.state === "missing") {
    field.classList.add("bad");
    toInput.setAttribute("aria-invalid", "true");
    return fill(
      slot,
      wrong(
        "This account does not exist on Stellar testnet yet. It needs some test XLM first, for example from Friendbot.",
      ),
    );
  }
  field.classList.add("warn");
  fill(slot, trustlineStep(v));
}

/** Waits until Stellar has the trustline, or never will. */
async function awaitTrustline(address: string, slot: Element): Promise<void> {
  const name = `trust:${address}`;
  const sent = pending(name);
  if (!sent) return;
  fill(
    slot,
    note(
      "",
      "clock",
      h(
        "p",
        {},
        "Waiting for Stellar. It is not known yet whether your transaction went through, so do not sign again. ",
        link(txUrl(chains.stellarTestnet, sent.hash), "See the transaction"),
        ".",
      ),
    ),
  );
  for (;;) {
    const result = await look(sent, settings().rpc);
    if (result === "waiting") {
      await new Promise((r) => setTimeout(r, 5000));
      continue;
    }
    keep(name, null);
    if (toInput.value.trim() !== address) return;
    lastChecked = null;
    await checkTo();
    if (result !== "landed")
      byId("to-check").prepend(
        wrong(
          "Your last transaction did not go through and no longer can. You can sign again.",
        ),
      );
    return;
  }
}

/** The account has not added tkBTC. Offer to do it, and say what gets signed. */
function trustlineStep(address: string): HTMLElement {
  const box = h("div", {});
  if (pending(`trust:${address}`)) {
    void awaitTrustline(address, box);
    return box;
  }
  const offer = h(
    "button",
    { type: "button", class: "btn slim line mt-s" },
    "Add tkBTC to my account",
  );
  offer.addEventListener(
    "click",
    task(async () => {
      try {
        const wallet = await connectWallet();
        if (wallet !== address)
          throw new Error(
            `Your wallet is on ${short(wallet)}. Only the owner of ${short(address)} can add tkBTC to it.`,
          );
      } catch (error) {
        return fill(box, wrong((error as Error).message));
      }
      offer.hidden = true;
      const { code, issuer, reference } = token!;
      fill(
        box,
        signPanel({
          title: "You are about to sign",
          what: [
            ["Operation", `Change trust: let your account hold ${code}`],
            ["Account", address],
            ["Issuer", issuer],
            [
              "Cost",
              "A small network fee. Stellar locks 0.5 XLM while you hold it.",
            ],
          ],
          button: "Sign in my wallet",
          sign: async () => {
            const { addTrustline } = await import("../lib/tx.ts");
            const name = `trust:${address}`;
            const result = await addTrustline(address, reference, (sent) =>
              keep(name, sent),
            );
            if (result !== "landed") return awaitTrustline(address, box);
            keep(name, null);
            say("tkBTC added");
            lastChecked = null;
            await checkTo();
            go.focus();
          },
        }),
      );
    }),
  );
  return h(
    "div",
    {},
    note(
      "warn",
      "alert",
      h("p", {}, h("strong", {}, "This account has not added tkBTC yet. ")),
      h(
        "p",
        {},
        `You can still send: your bitcoin waits at the deposit address until the owner adds it, while the deposit is under ${count(rules.fresh)} blocks old.`,
      ),
    ),
    offer,
    box,
  );
}

/* return address and rescue key */

function checkBack(): void {
  if (!backInput) return;
  const v = backInput.value.trim();
  const slot = byId("back-check");
  const field = byId("back-field");
  const problem = !v ? "" : looksSecret(v) ? "secret" : bitcoinProblem(v, true);
  if (problem === "secret") backInput.value = "";
  field.classList.toggle("bad", !!problem);
  backInput.setAttribute("aria-invalid", String(!!problem));
  fill(
    slot,
    problem === "secret"
      ? wrong(
          `That looked like a secret key, so we removed it. Enter an address, which starts with ${ADDRESS_PREFIX}q.`,
        )
      : problem
        ? wrong(problem)
        : v
          ? note(
              "",
              "check",
              h(
                "p",
                {},
                "Your bitcoin can come back here if the transfer cannot finish.",
              ),
            )
          : null,
  );
}

function makeRescueKey(): void {
  if (!backInput) return;
  const key = rescueKey();
  backInput.value = key.address;
  backInput.readOnly = true;
  rescueUnsaved = true;
  checkBack();
  const saved = h("input", { type: "checkbox", id: "saved", disabled: true });
  saved.addEventListener("change", () => (rescueUnsaved = !saved.checked));
  const get = h(
    "button",
    { type: "button", class: "btn slim line" },
    "Download the rescue key",
  );
  get.addEventListener("click", () => {
    download("toketoke-rescue-key.txt", rescueFile(key, rules.refundAfter));
    saved.disabled = false;
  });
  // For a browser that does not keep the download: the key can be copied instead.
  const written = h(
    "div",
    { id: "rescue-key", hidden: true },
    h("p", { class: "mono break mt-s" }, key.wif),
    h("p", {}, copyButton(key.wif, "Copy key")),
  );
  const show = h(
    "button",
    {
      type: "button",
      class: "copy small",
      "aria-expanded": "false",
      "aria-controls": "rescue-key",
    },
    "Show the key",
  );
  show.addEventListener("click", () => {
    written.hidden = !written.hidden;
    saved.disabled = false;
    show.textContent = written.hidden ? "Show the key" : "Hide the key";
    show.setAttribute("aria-expanded", String(!written.hidden));
  });
  const drop = h(
    "button",
    { type: "button", class: "copy small" },
    "Use my own address instead",
  );
  drop.addEventListener("click", () => {
    backInput.value = "";
    backInput.readOnly = false;
    rescueUnsaved = false;
    fill(byId("rescue"));
    checkBack();
    backInput.focus();
  });
  fill(
    byId("rescue"),
    h(
      "div",
      { class: "panel warn mt-s", id: "rescue-panel" },
      h("p", { class: "tag" }, "Save this key now"),
      h(
        "p",
        { class: "small" },
        "It was made in this browser and is stored nowhere else. Without the file, nobody can bring your bitcoin back, us included.",
      ),
      h("p", { class: "mt-s" }, get),
      h("p", { class: "mt-s" }, show),
      written,
      h(
        "label",
        { class: "check" },
        saved,
        "I saved the file or the key somewhere safe.",
      ),
      h("p", { class: "mt-s" }, drop),
    ),
  );
  get.focus();
}

/* the wallet's account */

async function useWallet(): Promise<void> {
  try {
    await connectWallet();
  } catch (error) {
    fill(byId("form-problem"), wrong((error as Error).message));
  }
}

async function showSender(): Promise<void> {
  const address = walletAddress();
  if (!out) return;
  if (!address) return;
  const balance = h("p", { class: "hint soft" });
  fill(byId("sender"), h("p", { class: "from addr" }, address), balance);
  try {
    if (!token) throw new Error("no token");
    const found = await readAccount(address, token.reference);
    if (found.state !== "ready")
      return void (balance.textContent = "This account holds no tkBTC.");
    const all = h(
      "button",
      { type: "button", class: "copy small" },
      "Send all of it",
    );
    all.addEventListener("click", () => {
      amountInput.value = found.balance;
      showAmount();
      amountInput.focus();
    });
    fill(balance, `You have ${found.balance} tkBTC. `, all);
  } catch {
    balance.textContent = "Your balance is unavailable right now.";
  }
}

/* submit */

const KEY = "toketoke.draft";

/** The same request keeps its key until it succeeds, so a retry cannot create a second transfer. */
function keyFor(request: TransferRequest): string {
  const text = JSON.stringify(request, (_, v: unknown) =>
    typeof v === "bigint" ? String(v) : v,
  );
  const [before, key] = (sessionStorage.getItem(KEY) ?? "\n").split("\n");
  if (before === text && key) return key;
  const fresh = crypto.randomUUID();
  sessionStorage.setItem(KEY, `${text}\n${fresh}`);
  return fresh;
}

async function submit(): Promise<void> {
  const problem = byId("form-problem");
  fill(problem);
  const value = amountValue();
  if (!value || typeof value === "string") {
    showAmount();
    if (!value) byId("amt-note").textContent = "Enter an amount.";
    amountInput.setAttribute("aria-invalid", "true");
    return amountInput.focus();
  }
  if (backInput) {
    checkBack();
    if (!backInput.value.trim()) {
      fill(
        byId("back-check"),
        wrong("Enter your Bitcoin address, or make a rescue key."),
      );
      return backInput.focus();
    }
    if (backInput.getAttribute("aria-invalid") === "true")
      return backInput.focus();
    if (rescueUnsaved) {
      fill(
        problem,
        wrong("Download the rescue key and confirm that you saved it."),
      );
      return byId("rescue-panel").querySelector("button")?.focus();
    }
  }
  const recipient = toInput.value.trim();
  if (!recipient) {
    fill(byId("to-check"), wrong("Enter the recipient."));
    return toInput.focus();
  }
  if (toInput.getAttribute("aria-invalid") === "true") return toInput.focus();
  let sender = walletAddress();
  if (out) {
    const before = sender;
    try {
      // Read again: the account can have changed in the wallet.
      sender = await connectWallet();
      if (before && before !== sender)
        throw new Error(
          `Freighter is now on ${short(sender)}. Check the account above and continue again.`,
        );
    } catch (error) {
      return fill(problem, wrong((error as Error).message));
    }
  }
  const request: TransferRequest = {
    asset: "btc",
    source_chain: source,
    destination_chain: destination,
    amount: out ? value : btc(value.units),
    recipient,
    ...(out
      ? { sender: sender! }
      : { refund_address: backInput!.value.trim() }),
  };
  go.disabled = true;
  const label = go.textContent;
  go.textContent = "Checking in your browser…";
  say("Checking");
  try {
    const key = keyFor(request);
    const made: CreatedTransfer = await api().createTransfer(request, {
      idempotencyKey: key,
    });
    const own = made.instructions;
    const kept = save(made.id, {
      request,
      key,
      ...(own?.type === "send_to_address" && {
        recovery: {
          address: own.address,
          witnessScript: own.witnessScript,
          refundAddress: request.refund_address!,
          refundAfter: own.refundAfter,
          operators: own.operators,
          cosigners: own.cosigners,
        },
      }),
    });
    // The next page could not show it, so nothing may be paid yet.
    if (!kept) {
      go.disabled = false;
      go.textContent = label;
      return fill(
        problem,
        wrong(
          "This browser keeps nothing, so the next page could not show what to do. Allow storage for this site and try again. Nothing moved.",
        ),
      );
    }
    sessionStorage.removeItem(KEY);
    location.assign(`/transfer/?id=${encodeURIComponent(made.id)}`);
  } catch (error) {
    fill(problem, wrong(problemText(error)));
    go.disabled = false;
    go.textContent = label;
  }
}

amountInput.addEventListener("input", showAmount);
let typing: ReturnType<typeof setTimeout>;
toInput.addEventListener("input", () => {
  clearTimeout(typing);
  typing = setTimeout(() => void checkTo(), 300);
});
toInput.addEventListener("change", () => {
  clearTimeout(typing);
  void checkTo();
});
backInput?.addEventListener("input", checkBack);
document.getElementById("make-key")?.addEventListener("click", makeRescueKey);
document.getElementById("use-wallet")?.addEventListener(
  "click",
  task(async () => {
    await useWallet();
    const address = walletAddress();
    if (!out && address) {
      toInput.value = address;
      void checkTo();
    }
  }),
);
window.addEventListener("wallet", () => void showSender());
form.addEventListener("submit", (event) => {
  event.preventDefault();
  void submit();
});
void showSender();
// Said once, when the page opens: the server's asset list is only ever compared.
if (token)
  void api()
    .listAssets()
    .then((assets) => {
      if (disagrees(assets, token.reference, token.contract))
        fill(byId("server-warning"), wrong(DISAGREES));
    })
    .catch(() => {});
