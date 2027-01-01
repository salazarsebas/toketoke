// The form of both directions, for every asset.
import {
  type Amount,
  ApiError,
  chains,
  type CreatedTransfer,
  type Route,
  stellarRecipient,
  type TransferRequest,
} from "toketoke";

import { type Account, readAccount } from "../lib/account.ts";
import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import {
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
  clock,
  count,
  percent,
  rescale,
  short,
  span,
  when,
} from "../lib/format.ts";
import { look } from "../lib/landing.ts";
import { txUrl } from "../lib/links.ts";
import { live } from "../lib/live.ts";
import { mark } from "../lib/marks.ts";
import { ADDRESS_PREFIX, NETWORK, NETWORK_LABEL } from "../lib/network.ts";
import { coins as shown, type Net, net, NETWORKS } from "../lib/networks.ts";
import { problemText } from "../lib/problem.ts";
import { rescueFile, rescueKey } from "../lib/rescue.ts";
import { signPanel } from "../lib/sign-panel.ts";
import { reasonText } from "../lib/states.ts";
import { keep, pending, save } from "../lib/store.ts";
import { disagrees, disagreesText, pinned } from "../lib/token.ts";
import {
  bitcoinProblem,
  looksSecret,
  memoProblem,
  nothingMoves,
  readAmount,
  stellarProblem,
  vaultProblem,
} from "../lib/validate.ts";
import { connectWallet, walletAddress } from "../lib/wallet.ts";

const form = byId<HTMLFormElement>("transfer");
const out = form.dataset.direction === "withdrawal";
let asset: Net =
  net(new URLSearchParams(location.search).get("asset") ?? "") ?? NETWORKS[0]!;

const unit = () => (out ? asset.token : asset.symbol);
const gotUnit = () => (out ? asset.symbol : asset.token);
/** What a person types: satoshis for BTC, the 7 decimals of Stellar for everything else. */
const decimals = () => (!out && !asset.route ? 8 : 7);
/** "Ethereum" of "Ethereum Sepolia". */
const shortName = () => asset.chainName.split(" ")[0]!;
const source = () => (out ? chains.stellarTestnet : asset.chain);
const destination = () => (out ? asset.chain : chains.stellarTestnet);

const amountInput = byId<HTMLInputElement>("amt");
const toInput = byId<HTMLInputElement>("to");
const backInput = out ? null : byId<HTMLInputElement>("back");
/** Where a deposit to a vault can be taken back to. */
const refundInput = out ? null : byId<HTMLInputElement>("refund-at");
const memoInput = out ? null : byId<HTMLInputElement>("memo");
const go = byId<HTMLButtonElement>("go");
const goNote = byId("go-note");

/** The routes of this direction. Null until they were read. */
let routes: Route[] | null = null;
let routeStaleSince: number | null = null;
const rules = settings().vault;
let checking = 0;
let lastChecked: string | null = null;
let quoting = 0;
/** Set while a rescue key exists whose file has not been saved. */
let rescueUnsaved = false;

const wrong = (text: string) => note("bad", "stop", h("p", {}, text));
const routeOf = (id: string) => routes?.find((r) => r.asset === id) ?? null;
const current = () => routeOf(asset.id);

/* the asset */

const badge = (route: Route | null): HTMLElement => {
  const [tone, text] = !routes
    ? ["", "unknown"]
    : !route
      ? ["bad", "unavailable"]
      : route.status === "paused"
        ? ["warn", "closed"]
        : ["ok", "open"];
  return h("span", { class: `badge ${tone}` }, text);
};

const picker = byId("picker");
const pick = byId<HTMLButtonElement>("asset");
const options = byId("assets");

function open(show: boolean): void {
  options.hidden = !show;
  pick.setAttribute("aria-expanded", String(show));
}

/** The list is built once, and only what changes is written again, so that focus stays. */
function showOptions(): void {
  if (!options.childElementCount)
    fill(
      options,
      NETWORKS.map((c) => {
        const button = h(
          "button",
          { type: "button", "data-asset": c.id },
          mark(c.id, out ? "stellar" : undefined),
          h("span", { class: `sym ${c.id}` }, out ? c.token : c.symbol),
          h("span", { class: "option-on" }, c.chainName),
          h("span", { class: "option-min" }),
          h("span", { class: "option-state" }),
        );
        button.addEventListener("click", () => {
          open(false);
          choose(c);
          pick.focus();
        });
        return h("li", {}, button);
      }),
    );
  for (const c of NETWORKS) {
    const button = options.querySelector(`[data-asset="${c.id}"]`)!;
    const route = routeOf(c.id);
    button.setAttribute("aria-current", String(c === asset));
    fill(
      button.querySelector(".option-min")!,
      route
        ? `Minimum ${shown(route.minimum)} ${out ? c.token : c.symbol}`
        : "",
    );
    fill(button.querySelector(".option-state")!, badge(route));
  }
}

pick.addEventListener("click", () => open(!!options.hidden));
picker.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || options.hidden) return;
  open(false);
  pick.focus();
});
document.addEventListener("click", (event) => {
  if (!picker.contains(event.target as Node)) open(false);
});
picker.addEventListener("focusout", (event) => {
  if (event.relatedTarget && !picker.contains(event.relatedTarget as Node))
    open(false);
});

/** Everything on the card that names the asset. */
function showAsset(): void {
  fill(byId("asset-mark"), mark(asset.id, out ? "stellar" : undefined));
  byId("asset-sym").textContent = unit();
  byId("asset-sym").className = `sym ${asset.id}`;
  byId("asset-on").textContent =
    `on ${out ? "Stellar testnet" : asset.route ? asset.chainName : `Bitcoin ${NETWORK_LABEL}`}`;
  byId("amt-unit").textContent = unit();
  byId("tab-out-to").textContent = `to ${shortName()}`;
  const query = asset.id === "btc" ? "" : `?asset=${asset.id}`;
  byId<HTMLAnchorElement>("tab-in").href = `/transfer/${query}`;
  byId<HTMLAnchorElement>("tab-out").href = `/withdraw/${query}`;
  if (out) {
    byId("to-label").textContent = `Recipient on ${shortName()}`;
    toInput.placeholder = !asset.route
      ? `${ADDRESS_PREFIX}q…`
      : asset.route.kind === "solana"
        ? "Solana address"
        : "0x…";
  } else {
    byId("back-field").hidden = !!asset.route;
    backInput!.placeholder = `${ADDRESS_PREFIX}q…`;
    byId("refund-field").hidden = !asset.route;
    byId("refund-label").textContent =
      `Your ${shortName()} address, for the way back`;
    refundInput!.placeholder =
      asset.route?.kind === "solana" ? "Solana address" : "0x…";
    toInput.placeholder = asset.route ? "G…, C… or M…" : "G… or C…";
  }
  showOptions();
  showNext();
  showWrong();
  showMemo();
}

function choose(next: Net): void {
  if (next === asset) return;
  asset = next;
  const url = new URL(location.href);
  if (asset.id === "btc") url.searchParams.delete("asset");
  else url.searchParams.set("asset", asset.id);
  history.replaceState(null, "", url);
  fill(byId("form-problem"));
  fill(byId("server-warning"));
  // An address of one network says nothing about another.
  if (out) toInput.value = "";
  else refundInput!.value = "";
  lastChecked = null;
  showAsset();
  showRoute();
  showAmount();
  void checkTo();
  void checkRefund();
  void showSender();
  compareAssets();
}

/* what the page says about the asset */

function showNext(): void {
  const { symbol, token, chainName: network, route } = asset;
  const list = out
    ? [
        `You sign one call on Stellar. It ${route ? "burns" : "takes"} your ${token}.`,
        "Operators and co-signers check it and sign the payment.",
        `The ${symbol} arrives at your address on ${network}.`,
      ]
    : route
      ? [
          "You get a deposit address that belongs to this transfer.",
          `Send ${symbol} to it from any wallet. There is nothing to connect.`,
          `It moves into the vault. Once that is final, ${token} is issued to the recipient.`,
        ]
      : [
          "You get a deposit address, computed again in your browser.",
          "Send the bitcoin from your wallet. Confirmations are counted.",
          "Operators check it, and tkBTC is issued to the recipient.",
        ];
  fill(
    byId("next"),
    list.map((text) => h("li", {}, text)),
  );
  goNote.textContent = closedNote();
}

const closedNote = () => {
  const route = current();
  if (routes && !route)
    return "This direction is not available right now. Send nothing.";
  if (route?.status === "paused")
    return "This direction is closed right now. Send nothing.";
  if (out)
    return "Nothing moves yet. You see what you sign before you sign it.";
  return asset.route
    ? `Nothing moves until you send ${asset.symbol}.`
    : "Nothing moves until you send bitcoin to the address.";
};

/** How many of each group have to sign. */
function groups() {
  const g = asset.route?.guardians;
  return g
    ? {
        operators: `${g.operator_quorum} of ${g.operators.length}`,
        cosigners: `${g.cosigner_quorum} of ${g.cosigners.length}`,
      }
    : {
        operators: `${rules.quorum} of ${rules.operators}`,
        cosigners: `${rules.cosign} of ${rules.cosigners}`,
      };
}

function showWrong(): void {
  const { symbol, token, chainName: network, route } = asset;
  const item = (title: string, text: string) =>
    h("div", {}, h("h3", {}, title), h("p", { class: "small soft" }, text));
  const days = Math.round(rules.refundAfter / 144);
  const list = !route
    ? out
      ? [
          item(
            "Withdrawals are stopped",
            "Someone who watches the bridge can stop payouts for 24 hours. Until a withdrawal is approved, you take your tkBTC back alone, whatever is stopped.",
          ),
          item(
            "Signers are missing",
            "Once approved, the bitcoin is owed to you. That stays written on Stellar, with the exact payment, until it is paid.",
          ),
          item(
            "The address was not yours",
            "We can tell that an address is valid, not whose it is. Once paid, nobody can call it back. Check it twice.",
          ),
        ]
      : [
          item(
            "The recipient cannot receive tkBTC yet",
            `Your bitcoin waits at the deposit address. It is credited once the owner adds tkBTC, while the deposit is under ${count(rules.fresh)} blocks old.`,
          ),
          item(
            "Bitcoin is slow",
            "The transfer waits, and its page shows each confirmation. You can close it and come back with the same link.",
          ),
          item(
            "toketoke disappears",
            `After ${count(rules.refundAfter)} blocks, about ${days} days, the key of your return address takes back a deposit that was never moved. That is written into the deposit address.`,
          ),
        ]
    : out
      ? [
          item(
            "It cannot be cancelled",
            `Your ${token} is burned when you sign. From then on the ${symbol} is owed to you, and that stays written on Stellar.`,
          ),
          item(
            "Signers are missing or the vault is at its daily limit",
            "The payment waits and is made later. There is no other way to get it.",
          ),
          item(
            "The address was not yours",
            "We can tell that an address is valid, not whose it is. Once paid, nobody can call it back. Check it twice.",
          ),
        ]
      : [
          item(
            "It is not moved into the vault",
            `While your ${symbol} waits at the deposit address, your refund address can take it back alone. Once it is in the vault it becomes ${token} for the recipient, and the way back closes.`,
          ),
          item(
            "You sent less than the minimum",
            "It waits at the address until more arrives there, or until your refund address takes it back.",
          ),
          item(
            "Something else was sent",
            `The vault takes only ${symbol} on ${network}. Other coins and other networks are lost.`,
          ),
        ];
  fill(byId("wrong"), list);
}

/* amount and quote */

function amountValue(): Amount | string | null {
  const text = amountInput.value;
  if (!text.trim()) return null;
  return readAmount(text, decimals(), unit(), current() ?? undefined);
}

/** The amount in the decimals of the chain it is on, as the API wants it. */
const onChain = (value: Amount): Amount =>
  rescale(value, out ? 7 : asset.decimals);

function showAmount(): void {
  const value = amountValue();
  const problem = typeof value === "string" ? value : "";
  amountInput.setAttribute("aria-invalid", String(!!problem));
  byId("amount-box").classList.toggle("bad", !!problem);
  byId("amt-note").textContent = problem;
  void quote(value);
}

async function quote(value: Amount | string | null): Promise<void> {
  const mine = ++quoting;
  const gets = byId("gets");
  const text = byId("gets-note");
  // Never leave an old quote next to an amount that changed.
  fill(gets);
  text.textContent = "enter an amount";
  showFee(null);
  if (!value || typeof value === "string") return;
  text.textContent = "asking…";
  await new Promise((r) => setTimeout(r, 250));
  if (mine !== quoting) return;
  try {
    const answer = await api().quote({
      asset: asset.id,
      source_chain: source(),
      destination_chain: destination(),
      amount: onChain(value),
    });
    if (mine !== quoting) return;
    fill(gets, `${shown(answer.receive)} ${gotUnit()}`);
    text.textContent = "";
    showFee(answer.fee);
  } catch (error) {
    if (mine !== quoting) return;
    text.textContent =
      error instanceof ApiError
        ? problemText(error)
        : `No quote: the API has not answered since ${clock(Date.now())}.`;
  }
}

function showFee(fee: Amount | null): void {
  const route = current();
  if (!route) return void (byId("fee").textContent = "unknown");
  const { next } = route.fee;
  const coming = next
    ? ` From ${when(next.from)}, at least ${shown(next.minimum)} ${gotUnit()}.`
    : "";
  const rate = `${percent(route.fee.basis_points)}, at least ${shown(route.fee.minimum)} ${gotUnit()}`;
  const network = out
    ? "Stellar takes a small fee in XLM"
    : "Your wallet adds its own fee";
  fill(
    byId("fee"),
    fee ? `${shown(fee)} ${gotUnit()}` : rate,
    h(
      "span",
      { class: "soft" },
      `${fee ? `${rate}. ` : ""}${network}.${coming}`,
    ),
  );
}

function showRoute(): void {
  const route = current();
  const limits = byId("amt-limits");
  const relies = byId("relies");
  showOptions();
  if (!amountInput.value.trim()) showFee(null);
  go.disabled = !!routes && route?.status !== "open";
  goNote.textContent = closedNote();
  if (!route) {
    const text = routeStaleSince
      ? `Limits and fees unavailable since ${clock(routeStaleSince)}.`
      : routes
        ? `${unit()} is not available right now.`
        : "Reading the limits…";
    limits.textContent = text;
    byId("min").textContent = "unknown";
    byId("time").textContent = "unknown";
    fill(relies, h("p", { class: "soft small" }, text));
    return;
  }
  const paused = route.status === "paused";
  limits.textContent = [
    `${shown(route.minimum)} to ${shown(route.maximum)} ${unit()} per transfer.`,
    paused
      ? ""
      : `${nothingMoves(route) ? "None" : shown(route.available)} can move right now.`,
    routeStaleSince
      ? `Read before ${clock(routeStaleSince)}, unavailable since.`
      : "",
  ]
    .filter(Boolean)
    .join(" ");
  byId("min").textContent = `${shown(route.minimum)} ${unit()}`;
  byId("time").textContent = `about ${span(route.estimated_seconds)}`;
  const vault = asset.route;
  const { operators, cosigners } = groups();
  const does = out ? "release" : "hold";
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
            `${reasonText(route.reason, "closed", asset.id)} Send nothing. `,
            h("a", { href: "/" }, "See the state of everything"),
          ),
        )
      : null,
    h(
      "p",
      { class: "small" },
      vault
        ? `Stellar cannot check ${asset.chainName} itself. It believes what ${operators} operators and ${cosigners} co-signers sign, and so do you.`
        : "The contract on Stellar checks the Bitcoin chain itself. Moving the bitcoin behind tkBTC takes two groups of keys.",
    ),
    rows([
      vault
        ? ["Checked on Stellar by", "two groups of guardians"]
        : [
            "Bitcoin confirmations waited for",
            String(
              out
                ? route.destination_confirmations
                : route.source_confirmations,
            ),
          ],
      [`Operators that ${does} the ${asset.symbol}`, operators],
      [`Co-signers that ${does} it too`, cosigners],
      vault
        ? [
            out ? "Once you signed" : "Way back",
            out ? "no cancel" : "your refund address, until it is in the vault",
            "sum",
          ]
        : out
          ? ["Until it is approved", "you can take it back alone", "sum"]
          : ["If it cannot finish", "your return key takes it back", "sum"],
    ]),
    h(
      "p",
      { class: "small soft mt-s" },
      "On this test network one party runs all of these keys.",
    ),
  );
}

/* recipient */

async function checkTo(): Promise<void> {
  const mine = ++checking;
  const v = toInput.value.trim();
  // Leaving the field fires again with the same text, which must not replace what is offered below it.
  if (v === lastChecked) return;
  lastChecked = v;
  showMemo();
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
  const vault = out ? asset.route : null;
  const problem = vault
    ? await vaultProblem(vault, v)
    : out
      ? bitcoinProblem(v)
      : stellarProblem(v, !!asset.route);
  if (mine !== checking) return;
  if (problem) return fail(problem);
  if (vault)
    return fill(
      slot,
      note(
        "",
        "check",
        h(
          "p",
          {},
          `A valid ${shortName()} address. Check that it is yours: the payment cannot be called back.`,
        ),
      ),
    );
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
  // An M address is an account with its memo, and the account is what has to be able to receive.
  const named = v.startsWith("M") ? stellarRecipient(v) : null;
  const account = named?.to ?? v;
  const carries = named
    ? `This address carries the memo ${named.memo} in itself. `
    : "";
  if (v.startsWith("C"))
    return fill(
      slot,
      note(
        "",
        "info",
        h(
          "p",
          {},
          `A contract address. Contracts need nothing added to receive ${asset.token}.`,
        ),
      ),
    );

  fill(
    slot,
    note("", "clock", h("p", {}, "Checking this account on Stellar…")),
  );
  let found: Account;
  try {
    const ours = pinned(asset.id);
    if (!ours) throw new Error("no token");
    found = await readAccount(account, ours.reference);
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
          `This account could not be checked right now. Make sure it exists and has added ${asset.token}.`,
        ),
      ),
    );
  }
  if (mine !== checking) return;
  if (found.state === "ready")
    return fill(
      slot,
      note(
        "",
        "check",
        h("p", {}, `${carries}This account can receive ${asset.token}.`),
      ),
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
  fill(slot, trustlineStep(account));
}

/* the memo, which only accounts that an exchange shares need */

const memoField = () => byId("memo-field");
/** Whether the person asked for the field. */
let memoAsked = false;

function showMemo(): void {
  if (out) return;
  // It is of a classic account on a network with a vault, and an M address has its own.
  const can = !!asset.route && !/^[CM]/.test(toInput.value.trim());
  byId("memo-offer").hidden = !can || memoAsked;
  memoField().hidden = !can || !memoAsked;
}

/** What goes into the request, and nothing when no memo is wanted. */
const memoValue = (): string =>
  !out && !memoField().hidden ? memoInput!.value.trim() : "";

function checkMemo(): boolean {
  if (out) return true;
  const v = memoValue();
  const problem = v ? memoProblem(v) : "";
  memoField().classList.toggle("bad", !!problem);
  memoInput!.setAttribute("aria-invalid", String(!!problem));
  fill(byId("memo-check"), problem ? wrong(problem) : null);
  return !problem;
}

/* the refund address of a deposit to a vault */

let refundChecking = 0;

async function checkRefund(): Promise<boolean> {
  if (!refundInput) return true;
  const mine = ++refundChecking;
  const route = asset.route;
  const v = route ? refundInput.value.trim() : "";
  const slot = byId("refund-check");
  const field = byId("refund-field");
  const secret = !!v && looksSecret(v);
  if (secret) refundInput.value = "";
  const problem = secret
    ? "That looked like a secret key or a recovery phrase, so we removed it. Enter an address."
    : v
      ? await vaultProblem(route!, v)
      : "";
  if (mine !== refundChecking) return false;
  field.classList.toggle("bad", !!problem);
  refundInput.setAttribute("aria-invalid", String(!!problem));
  fill(
    slot,
    problem
      ? wrong(problem)
      : v
        ? note(
            "",
            "check",
            h(
              "p",
              {},
              `A valid ${shortName()} address. Check that you can sign with it: nothing else can use this way back.`,
            ),
          )
        : null,
  );
  return !problem;
}

/** Waits until Stellar has the trustline, or never will. */
async function awaitTrustline(address: string, slot: Element): Promise<void> {
  const name = `trust:${address}:${asset.id}`;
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
  const name = `trust:${address}:${asset.id}`;
  if (pending(name)) {
    void awaitTrustline(address, box);
    return box;
  }
  const offer = h(
    "button",
    { type: "button", class: "btn slim line mt-s" },
    `Add ${asset.token} to my account`,
  );
  offer.addEventListener(
    "click",
    task(async () => {
      try {
        const wallet = await connectWallet();
        if (wallet !== address)
          throw new Error(
            `Your wallet is on ${short(wallet)}. Only the owner of ${short(address)} can add ${asset.token} to it.`,
          );
      } catch (error) {
        return fill(box, wrong((error as Error).message));
      }
      offer.hidden = true;
      const { code, issuer, reference } = pinned(asset.id)!;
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
            const result = await addTrustline(address, reference, (sent) =>
              keep(name, sent),
            );
            if (result !== "landed") return awaitTrustline(address, box);
            keep(name, null);
            say(`${code} added`);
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
      h(
        "p",
        {},
        h("strong", {}, `This account has not added ${asset.token} yet. `),
      ),
      h(
        "p",
        {},
        asset.route
          ? `You can still send: the transfer waits until the owner adds ${asset.token}.`
          : `You can still send: your bitcoin waits at the deposit address until the owner adds it, while the deposit is under ${count(rules.fresh)} blocks old.`,
      ),
    ),
    offer,
    box,
  );
}

/* return address and rescue key */

function checkBack(): void {
  if (!backInput) return;
  const v = asset.route ? "" : backInput.value.trim();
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
      class: "copy",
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
    { type: "button", class: "copy" },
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
      { class: "rescue-box mt-s", id: "rescue-panel" },
      h("p", { class: "label" }, "Save this key now"),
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
  const { id, token } = asset;
  const stellar = pinned(id);
  const balance = h("p", { class: "hint soft" });
  fill(byId("sender"), h("p", { class: "from addr" }, address), balance);
  try {
    if (!stellar) throw new Error("no token");
    const found = await readAccount(address, stellar.reference);
    if (id !== asset.id) return;
    if (found.state !== "ready")
      return void (balance.textContent = `This account holds no ${token}.`);
    const all = h(
      "button",
      { type: "button", class: "copy" },
      "Send all of it",
    );
    all.addEventListener("click", () => {
      amountInput.value = found.balance;
      showAmount();
      amountInput.focus();
    });
    fill(balance, `You have ${found.balance} ${token}. `, all);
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
  if (backInput && !asset.route) {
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
  if (out && asset.route) {
    const wrongAddress = await vaultProblem(asset.route, recipient);
    if (wrongAddress) return toInput.focus();
  }
  if (toInput.getAttribute("aria-invalid") === "true") return toInput.focus();
  const refundAt = asset.route && refundInput ? refundInput.value.trim() : "";
  if (asset.route && refundInput) {
    if (!refundAt) {
      fill(
        byId("refund-check"),
        wrong(`Enter your ${shortName()} address, for the way back.`),
      );
      return refundInput.focus();
    }
    if (!(await checkRefund())) return refundInput.focus();
    if (!checkMemo()) return memoInput!.focus();
  }
  const memo = asset.route ? memoValue() : "";
  let sender = walletAddress();
  if (out) {
    const before = sender;
    try {
      // Read again: the account can have changed in the wallet.
      sender = await connectWallet();
      if (before && before !== sender)
        throw new Error(
          `Varial is now on ${short(sender)}. Check the account above and continue again.`,
        );
    } catch (error) {
      return fill(problem, wrong((error as Error).message));
    }
  }
  const request: TransferRequest = {
    asset: asset.id,
    source_chain: source(),
    destination_chain: destination(),
    amount: onChain(value),
    recipient,
    ...(out
      ? { sender: sender! }
      : asset.route
        ? { refund_address: refundAt, ...(memo && { memo }) }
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
      ...(own?.type === "send_to_vault" && {
        way: {
          address: refundAt,
          inner: own.refund.inner,
          deposit: own.address,
          call: own.refund.call,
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

/** The server's asset list is only ever compared. */
function compareAssets(): void {
  const { id, token } = asset;
  const ours = pinned(id);
  if (!ours) return;
  void api()
    .listAssets()
    .then((assets) => {
      if (
        id === asset.id &&
        disagrees(assets, ours.reference, ours.contract, id)
      )
        fill(byId("server-warning"), wrong(disagreesText(token)));
    })
    .catch(() => {});
}

amountInput.addEventListener("input", showAmount);
let typing: ReturnType<typeof setTimeout>;
let typingRefund: ReturnType<typeof setTimeout>;
toInput.addEventListener("input", () => {
  clearTimeout(typing);
  typing = setTimeout(() => void checkTo(), 300);
});
backInput?.addEventListener("input", checkBack);
refundInput?.addEventListener("input", () => {
  clearTimeout(typingRefund);
  typingRefund = setTimeout(() => void checkRefund(), 300);
});
memoInput?.addEventListener("input", checkMemo);
document.getElementById("memo-offer")?.addEventListener("click", () => {
  memoAsked = true;
  showMemo();
  memoInput!.focus();
});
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
showAsset();
showRoute();
live(
  () => api().listRoutes({ direction: out ? "withdrawal" : "deposit" }),
  ({ value, failingSince }) => {
    const before = JSON.stringify(current(), (_, v: unknown) => String(v));
    routes = value ?? null;
    routeStaleSince = failingSince;
    showRoute();
    // Only a change of limits or fees asks for a new quote.
    if (before !== JSON.stringify(current(), (_, v: unknown) => String(v)))
      showAmount();
  },
);
void showSender();
compareAssets();
