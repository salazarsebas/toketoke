// One transfer, at a link that can be shared and reloaded.
import {
  ApiError,
  chains,
  type ChainTransaction,
  type Instructions,
  type TransferDetail,
  transferSalt,
  withdrawalId,
} from "toketoke";

import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import {
  amount as bigAmount,
  byId,
  type Child,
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
import { clock, count, fixed, short, span, when } from "../lib/format.ts";
import { labCommands } from "../lib/lab.ts";
import { type Landing, look } from "../lib/landing.ts";
import { isHash, txUrl } from "../lib/links.ts";
import { live, unavailable } from "../lib/live.ts";
import { BITCOIN, LAB, NETWORK } from "../lib/network.ts";
import {
  type Recovery,
  recoveryFile,
  serverRecovery,
} from "../lib/recovery.ts";
import { signPanel } from "../lib/sign-panel.ts";
import { canCancel, describe, reasonText, stepOf } from "../lib/states.ts";
import { keep, load, pending, save } from "../lib/store.ts";
import { DISAGREES, pinned } from "../lib/token.ts";
import { chainLabel } from "../lib/views.ts";
import { connectWallet } from "../lib/wallet.ts";

const id = new URLSearchParams(location.search).get("id") ?? "";
const view = byId("view");

const chainName = chainLabel;
const sideOf = (chain: string) =>
  chain === chains.stellarTestnet ? "stellar" : "out";
const mark = (chain: string) =>
  h("img", {
    src:
      chain === chains.stellarTestnet
        ? "/marks/stellar-white.svg"
        : "/marks/bitcoin.svg",
    alt: "",
    width: 20,
    height: 20,
  });

let checked: Instructions | null = null;
let checkFailed = "";
let checkingInstructions = false;
let height: number | null = null;
let shown = "";
let run: () => Promise<void>;
/** The way back of this deposit, kept here too in case the browser keeps nothing. */
let mine: Recovery | null = null;
let keptNothing = false;
/** Set while the wallet and Stellar are busy, so that the panel that waits is not replaced. */
let busy = false;
let added = false;
/** Transactions that turned out not to have gone through. */
const lost = new Set<string>();

const recoveryOf = () => mine ?? load(id)?.recovery ?? null;

/**
 * The deposit address and the call to sign are never taken from a read. The browser
 * that made the transfer asks again with the same key and checks what comes back.
 */
async function instructions(transfer: TransferDetail): Promise<void> {
  const saved = load(id);
  if (
    !saved?.request ||
    checked ||
    checkingInstructions ||
    transfer.status !== "awaiting_funds"
  )
    return;
  checkingInstructions = true;
  checkFailed = "";
  try {
    const again = await api().createTransfer(saved.request, {
      idempotencyKey: saved.key,
      expectedId: id,
    });
    checked = again.instructions;
    if (checked?.type === "send_to_address") {
      const { address, witnessScript, refundAfter, operators, cosigners } =
        checked;
      mine = {
        address,
        witnessScript,
        refundAddress: saved.request.refund_address!,
        refundAfter,
        operators,
        cosigners,
      };
      keptNothing = !save(id, { ...saved, recovery: mine });
    }
  } catch (error) {
    const { problemText } = await import("../lib/problem.ts");
    checkFailed = problemText(error);
  }
  checkingInstructions = false;
  shown = "";
  render(transfer);
}

async function qr(text: string, target: HTMLElement): Promise<void> {
  const { toCanvas } = await import("qrcode");
  const canvas = h("canvas", {
    role: "img",
    "aria-label": "QR code with the deposit address and amount",
  });
  await toCanvas(canvas, text, {
    margin: 0,
    width: 320,
    color: { dark: "#0A2E38", light: "#FFFFFF" },
  });
  fill(target, canvas);
}

/** Groups of four, with the first and last in bold, so that a person can compare them. */
function spaced(address: string): HTMLElement {
  const groups = address.match(/.{1,4}/g) ?? [];
  return h(
    "p",
    { class: "full-addr mt-s", id: "address", "aria-label": address },
    groups.map((g, i) => [
      i === 0 || i === groups.length - 1 ? h("b", {}, g) : g,
      " ",
    ]),
  );
}

function saveButton(details: Recovery): HTMLElement {
  const button = h(
    "button",
    { type: "button", class: "btn slim line" },
    "Save recovery details",
  );
  button.addEventListener("click", () =>
    download(
      `toketoke-recovery-${id}.txt`,
      recoveryFile(id, details, location.href),
    ),
  );
  return h("p", { class: "mt-s" }, button);
}

/**
 * The way back of a deposit, in every state until it is over. From this browser's own copy
 * when it has one, so that the server is not needed. The server's script is only a stand-in.
 */
function wayBack(transfer: TransferDetail | null): Child {
  const local = recoveryOf();
  if (local) return saveButton(local);
  if (transfer?.next_action?.type !== "claim_refund") return null;
  const found = serverRecovery(
    transfer.next_action.witness_script,
    transfer.refund_address ?? "",
  );
  if (!found)
    return note(
      "bad",
      "stop",
      h(
        "p",
        {},
        "The server's recovery data is wrong, so there is no file to save. Open this page in the browser that created the transfer.",
      ),
    );
  return [
    note(
      "warn",
      "alert",
      h(
        "p",
        {},
        "This browser has no copy of its own, so these details come from the server. They are right only if you paid this address: ",
        h("span", { class: "mono break" }, found.address),
      ),
    ),
    saveButton(found),
  ];
}

function inTheLab(address: string, btc: string): HTMLElement {
  const { pay, mine } = labCommands(address, btc);
  const command = (name: string, text: string) =>
    h(
      "div",
      { class: "code mt-s" },
      h("header", {}, h("span", {}, name), copyButton(text, "Copy")),
      h("pre", { tabindex: 0, role: "group", "aria-label": name }, text),
    );
  return h(
    "div",
    { class: "mt" },
    h("h3", {}, "Pay it from this machine"),
    h(
      "p",
      { class: "hint soft" },
      "Run these in a terminal, one after the other.",
    ),
    command("Send the bitcoin", pay),
    command("Mine blocks to confirm it", mine),
  );
}

function depositPanel(): Child {
  if (checked?.type !== "send_to_address") return null;
  const value = fixed(checked.amount);
  const uri = `bitcoin:${checked.address}?amount=${value}`;
  const code = h("div", { class: "qr" });
  void qr(uri, code);
  return h(
    "div",
    { class: "widget mt" },
    h("h2", { class: "h3" }, "Send exactly this amount"),
    h(
      "div",
      { class: "give mt" },
      code,
      h(
        "div",
        {},
        h("p", { class: "cap soft" }, "Amount"),
        h("p", { class: "h2" }, `${value} BTC`),
        h("p", {}, copyButton(value, "Copy amount")),
        h(
          "p",
          { class: "cap soft mt-s" },
          `To this Bitcoin ${NETWORK} address`,
        ),
        spaced(checked.address),
        h("p", {}, copyButton(checked.address, "Copy address")),
      ),
    ),
    note(
      "",
      "check",
      h(
        "p",
        {},
        "Computed again in your browser from the bridge contract's keys. It matches what the server sent.",
      ),
    ),
    h(
      "p",
      { class: "small mt-s" },
      `If nobody moves your deposit, the key of your return address takes it back after ${count(checked.refundAfter)} blocks. Moving it takes ${checked.operators.threshold} of ${checked.operators.total} operators and ${checked.cosigners.threshold} of ${checked.cosigners.total} co-signers.`,
    ),
    note(
      "warn",
      "alert",
      h(
        "p",
        {},
        h("strong", {}, LAB ? "Regtest only. " : "Signet only. "),
        `At least ${fixed(checked.minimum)} BTC. These coins have no value.`,
      ),
    ),
    LAB ? inTheLab(checked.address, value) : null,
  );
}

async function ownerWallet(owner: string): Promise<void> {
  const wallet = await connectWallet();
  if (wallet !== owner)
    throw new Error(
      `Your wallet is on ${short(wallet)}. This withdrawal belongs to ${short(owner)}.`,
    );
}

const sentLink = (hash: string) =>
  link(txUrl(chains.stellarTestnet, hash), "See the transaction");

/** What was signed and sent, as far as Stellar has said. */
function sentNote(name: string, landed: string): Child {
  const sent = pending(name);
  if (!sent) return null;
  return note(
    "",
    "clock",
    h(
      "p",
      {},
      sent.landed
        ? landed
        : "Waiting for Stellar. It is not known yet whether your transaction went through, so do not sign again. This page keeps asking. ",
      sentLink(sent.hash),
      ".",
    ),
  );
}

const lostNote = (name: string): Child =>
  lost.has(name)
    ? note(
        "warn",
        "alert",
        h(
          "p",
          {},
          "Your last transaction did not go through and no longer can. You can sign again.",
        ),
      )
    : null;

/** Runs a signature without the page being redrawn under it. */
async function whileBusy(run_: () => Promise<void>): Promise<void> {
  busy = true;
  try {
    await run_();
  } finally {
    busy = false;
  }
  shown = "";
  await run();
}

function signing(transfer: TransferDetail): Child {
  const saved = load(id);
  if (checked?.type !== "invoke_stellar_contract" || !saved) return null;
  const name = `sent:${id}`;
  if (pending(name))
    return sentNote(
      name,
      "You signed and sent it, and Stellar has it. The server has not recorded it yet. ",
    );
  const call = checked;
  const { sender = "", recipient, amount } = saved.request;
  return [
    lostNote(name),
    signPanel({
      title: "You are about to sign",
      what: [
        ["Contract call", `bridge.${call.function}`],
        ["Bridge contract", call.contract],
        ["From your account", sender],
        ["Amount taken", `${fixed(amount)} tkBTC`],
        ["Bitcoin paid to", recipient],
      ],
      reported: [
        ["Fee, from that amount", `${fixed(transfer.amounts.fee)} BTC`],
        ["You receive", `${fixed(transfer.amounts.expected)} BTC`],
      ],
      button: "Sign in my wallet",
      sign: () =>
        whileBusy(async () => {
          await ownerWallet(sender);
          const { invoke } = await import("../lib/tx.ts");
          await invoke(
            sender,
            call.contract,
            call.function,
            call.arguments.map((a) => a.value),
            (sent) => keep(name, sent),
          );
          lost.delete(name);
          say("Sent");
        }),
    }),
  ];
}

function cancelPanel(transfer: TransferDetail): Child {
  const { sender, message_id: message } = transfer;
  const { bridge } = settings();
  if (!canCancel(transfer) || !sender || !message || !bridge) return null;
  const name = `cancelled:${id}`;
  if (pending(name))
    return sentNote(
      name,
      "Cancel sent, and Stellar has it. Waiting for the server to see it. ",
    );
  const box = h("div", {});
  const open = h(
    "button",
    { type: "button", class: "btn slim line" },
    "Cancel and take my tkBTC back",
  );
  open.addEventListener(
    "click",
    task(async () => {
      open.hidden = true;
      // The id is computed here: the server's is only compared, never signed on its word.
      const own = await withdrawalId(sender, await transferSalt(id)).catch(
        () => "",
      );
      if (own !== message)
        return fill(
          box,
          note(
            "bad",
            "stop",
            h(
              "p",
              {},
              "The server names a withdrawal that is not this one, so nothing is offered to sign.",
            ),
          ),
        );
      fill(
        box,
        signPanel({
          title: "You are about to sign",
          what: [
            ["Contract call", "bridge.cancel"],
            ["Bridge contract", bridge],
            ["Withdrawal", own],
            ["tkBTC returns to", sender],
          ],
          button: "Sign in my wallet",
          sign: () =>
            whileBusy(async () => {
              await ownerWallet(sender);
              const [{ invoke }, { nativeToScVal, Address }] =
                await Promise.all([
                  import("../lib/tx.ts"),
                  import("@stellar/stellar-sdk"),
                ]);
              const args = [
                nativeToScVal(
                  Uint8Array.from(own.match(/../g)!, (b) => parseInt(b, 16)),
                  { type: "bytes" },
                ),
                new Address(sender).toScVal(),
              ];
              await invoke(
                sender,
                bridge,
                "cancel",
                args.map((a) => a.toXDR("base64")),
                (sent) => keep(name, sent),
              );
              lost.delete(name);
            }),
        }),
      );
    }),
  );
  return h("div", { class: "acts mt" }, lostNote(name), open, box);
}

function trustPanel(account: string, asset: string): Child {
  const ours = pinned();
  if (!ours || asset !== ours.reference)
    return note("bad", "stop", h("p", {}, DISAGREES));
  const name = `trust:${account}`;
  if (pending(name)) return sentNote(name, "Stellar has your transaction. ");
  if (added)
    return note(
      "",
      "check",
      h("p", {}, "tkBTC added. The bridge tries again on its own."),
    );
  return [
    lostNote(name),
    signPanel({
      title: "Add tkBTC, then the bridge tries again",
      what: [
        ["Operation", `Change trust: let the account hold ${ours.code}`],
        ["Account", account],
        ["Issuer", ours.issuer],
        [
          "Cost",
          "A small network fee. Stellar locks 0.5 XLM while you hold it.",
        ],
      ],
      button: "Sign in my wallet",
      sign: () =>
        whileBusy(async () => {
          await ownerWallet(account);
          const { addTrustline } = await import("../lib/tx.ts");
          const result = await addTrustline(account, ours.reference, (sent) =>
            keep(name, sent),
          );
          lost.delete(name);
          if (result !== "landed") return;
          keep(name, null);
          added = true;
          say("tkBTC added");
        }),
    }),
  ];
}

/** Asks Stellar about what was sent and is not yet known to have arrived. */
async function settle(transfer: TransferDetail): Promise<void> {
  const names = [`sent:${id}`, `cancelled:${id}`];
  if (transfer.next_action?.type === "add_trustline")
    names.push(`trust:${transfer.next_action.account}`);
  for (const name of names) {
    const sent = pending(name);
    if (!sent || sent.landed) continue;
    const result: Landing = await look(sent, settings().rpc);
    if (result === "waiting") continue;
    if (result === "landed") {
      const trust = name.startsWith("trust:");
      keep(name, trust ? null : { ...sent, landed: true });
      added ||= trust;
    } else {
      keep(name, null);
      lost.add(name);
    }
  }
}

function actions(transfer: TransferDetail): Child {
  const action = transfer.next_action;
  // Only while nothing has moved: an address or a call to sign must not outlive that.
  const parts: Child[] =
    transfer.status === "awaiting_funds"
      ? [depositPanel(), signing(transfer)]
      : [];
  if (checkFailed) parts.push(note("bad", "stop", h("p", {}, checkFailed)));
  if (transfer.status === "awaiting_funds") {
    if (!load(id))
      parts.push(
        note(
          "",
          "info",
          h(
            "p",
            {},
            transfer.direction === "deposit"
              ? "The deposit address is shown only in the browser that created this transfer, because only there can it be checked."
              : "Only the browser that created this withdrawal can ask you to sign it.",
          ),
        ),
      );
    else if (!checked && !checkFailed)
      parts.push(
        note(
          "",
          "clock",
          h("p", {}, "Checking the instructions in your browser…"),
        ),
      );
  }
  if (action?.type === "add_trustline")
    parts.push(trustPanel(action.account, action.asset));
  if (action?.type === "claim_refund") {
    const opens = Number(action.opens_at_height);
    const left = height === null ? null : opens - height;
    parts.push(
      h(
        "div",
        { class: "mt" },
        h("h2", { class: "h3" }, "Taking it back"),
        rows([
          ["Your key can spend it from block", count(opens)],
          [
            "Bitcoin is at block",
            height === null ? "unavailable" : count(height),
          ],
          [
            "Blocks still to wait",
            left === null
              ? "unavailable"
              : left > 0
                ? `${count(left)}, about ${span(left * 600)}`
                : "none: you can spend it now",
          ],
        ]),
      ),
    );
  }
  if (
    (transfer.direction === "deposit" || recoveryOf()) &&
    !["completed", "refunded"].includes(transfer.status)
  ) {
    if (keptNothing)
      parts.push(
        note(
          "warn",
          "alert",
          h(
            "p",
            {},
            h("strong", {}, "This browser keeps nothing. "),
            "Save the recovery details now: without them a deposit that is never credited cannot be taken back.",
          ),
        ),
      );
    parts.push(wayBack(transfer));
  }
  parts.push(cancelPanel(transfer));
  return parts;
}

function confirmations(tx: ChainTransaction | null): Child {
  if (
    !tx ||
    tx.chain !== BITCOIN ||
    tx.required_confirmations < 2 ||
    tx.required_confirmations > 12
  )
    return null;
  const done = Math.min(Number(tx.confirmations), tx.required_confirmations);
  const list = h(
    "ol",
    {
      class: "cells mt",
      "aria-label": `${done} of ${tx.required_confirmations} Bitcoin confirmations`,
    },
    Array.from({ length: tx.required_confirmations }, (_, i) =>
      h(
        "li",
        { class: i < done ? "on" : i === done ? "next" : null },
        h("b", {}, i + 1),
        i < done ? "seen" : i === done ? "next" : " ",
      ),
    ),
  );
  list.style.gridTemplateColumns = `repeat(${Math.min(tx.required_confirmations, 6)}, minmax(0, 1fr))`;
  return list;
}

function transaction(
  name: string,
  tx: ChainTransaction | null,
  chain: string,
): Child {
  if (!tx)
    return h(
      "p",
      { class: "small soft mt-s" },
      `${name}: nothing on ${chainName(chain)} yet.`,
    );
  const hash = isHash(tx.hash) ? tx.hash : null;
  const url = txUrl(tx.chain, tx.hash);
  return h(
    "div",
    { class: "mt" },
    h("h3", {}, name),
    rows([
      ["Network", chainName(tx.chain)],
      ["Transaction", h("span", { class: "mono" }, hash ?? "not readable")],
      [
        "Confirmations",
        `${count(tx.confirmations)} of ${count(tx.required_confirmations)} needed`,
      ],
      // The lab's chain has no explorer: the id above is there to copy.
      ...(LAB && tx.chain === BITCOIN
        ? []
        : ([
            ["Explorer", url ? link(url, "Open transaction") : "not available"],
          ] as [Child, Child][])),
    ]),
    hash ? h("p", { class: "mt-s" }, copyButton(hash, "Copy hash")) : null,
  );
}

/** An address as the server has it, unless it is something else than an address. */
const address = (value: string | null) =>
  h(
    "span",
    { class: "mono break" },
    /^[A-Za-z0-9]{14,90}$/.test(value ?? "") ? value : "not readable",
  );

function render(transfer: TransferDetail): void {
  if (busy) return;
  const account =
    transfer.next_action?.type === "add_trustline"
      ? transfer.next_action.account
      : "";
  const signed = [`sent:${id}`, `cancelled:${id}`, `trust:${account}`].map(
    (name) => [pending(name), lost.has(name)],
  );
  const key = `${transfer.version}|${transfer.source_transaction?.confirmations}|${transfer.destination_transaction?.confirmations}|${height}|${JSON.stringify(signed)}`;
  if (key === shown) return;
  const before = shown;
  shown = key;
  const words = describe(transfer);
  const incoming = transfer.direction === "deposit";
  const done = transfer.status === "completed";
  const [a, b] = [
    sideOf(transfer.source_chain),
    sideOf(transfer.destination_chain),
  ];
  const sent = transfer.amounts.sent;
  const got = transfer.amounts.received ?? transfer.amounts.expected;
  const [fromUnit, toUnit] = incoming ? ["BTC", "tkBTC"] : ["tkBTC", "BTC"];
  // What the person asked to send, when nothing has been seen yet and this browser made the request.
  const request = load(id)?.request;
  const asked = request?.amount;
  const leaving =
    sent ?? (asked?.decimals === (incoming ? 8 : 7) ? asked : null);
  document.title = `${words.title} | toketoke`;
  // The three answers go in whichever half has room, so the first screen holds them.
  const crowded =
    transfer.status === "awaiting_funds" || transfer.next_action !== null;
  const facts = h(
    "div",
    { class: "facts stacked" },
    h("div", {}, h("h2", {}, "Where the money is"), h("p", {}, words.where)),
    h("div", {}, h("h2", {}, "What happens next"), h("p", {}, words.next)),
    h(
      "div",
      {},
      h("h2", {}, "What you can do"),
      h("p", {}, words.can),
      h(
        "p",
        { class: "mt-s" },
        h(
          "button",
          { type: "button", class: "copy small", id: "again" },
          "Check again now",
        ),
      ),
    ),
  );

  fill(
    view,
    h(
      "div",
      { class: "split refs" },
      h(
        "section",
        { class: `half ${a}` },
        h(
          "div",
          { class: "col" },
          h("span", {}, "Transfer ", h("b", { class: "mono break" }, id)),
          h("a", { href: "/activity/" }, "All transfers"),
        ),
      ),
      h(
        "section",
        { class: `half ${b}` },
        h(
          "div",
          { class: "col" },
          h(
            "span",
            { class: "soft" },
            "Anyone with the link can follow this transfer",
          ),
          copyButton(location.href, "Copy link"),
        ),
      ),
    ),
    h(
      "div",
      { class: "split stack xfer" },
      h(
        "section",
        { class: `half ${a}` },
        h(
          "div",
          { class: "col" },
          h(
            "p",
            { class: "who" },
            mark(transfer.source_chain),
            chainName(transfer.source_chain),
            h("span", { class: "soft" }, "Leaves"),
          ),
          h(
            "div",
            { class: "amount" },
            leaving
              ? bigAmount(fixed(leaving), fromUnit, !sent)
              : h("p", { class: "soft mt-s" }, "Nothing seen yet."),
          ),
          stepOf(transfer)
            ? h("p", { class: "tag", id: "status-tag" }, stepOf(transfer))
            : null,
          h("h1", {}, words.title),
          transfer.reason
            ? h("p", { class: "lead" }, reasonText(transfer.reason))
            : null,
          h(
            "p",
            { class: "small soft mt-s" },
            LAB
              ? "This state comes from the toketoke server. Check transaction ids on your own chain or a public explorer."
              : "This state comes from the toketoke server. The transaction links lead to public explorers, where you can check it.",
          ),
          confirmations(
            incoming
              ? transfer.source_transaction
              : transfer.destination_transaction,
          ),
          actions(transfer),
          crowded ? null : facts,
        ),
      ),
      h(
        "section",
        { class: `half ${b}` },
        h(
          "div",
          { class: "col" },
          h(
            "p",
            { class: "who" },
            mark(transfer.destination_chain),
            chainName(transfer.destination_chain),
            h("span", { class: "soft" }, "Arrives"),
          ),
          h("div", { class: "amount" }, bigAmount(fixed(got), toUnit, !done)),
          h(
            "p",
            { class: "state mt-s" },
            done
              ? "Delivered and final"
              : transfer.status === "refunded"
                ? "Not delivered: returned"
                : transfer.status === "expired"
                  ? "Not delivered"
                  : "Not delivered yet",
          ),
          h(
            "div",
            { class: "mt" },
            rows([
              ["Recipient", address(request?.recipient ?? transfer.recipient)],
              ["Fee", `${fixed(transfer.amounts.fee)} ${toUnit}`],
              transfer.refund_address
                ? [
                    incoming
                      ? "If it cannot finish"
                      : "Cancelled tkBTC goes to",
                    address(request?.refund_address ?? transfer.refund_address),
                  ]
                : [
                    "Sender",
                    transfer.sender ? address(transfer.sender) : "not known",
                  ],
              [
                "Estimated finish",
                transfer.estimated_completion_at && !transfer.final
                  ? when(transfer.estimated_completion_at)
                  : "no estimate",
              ],
              ["Created", when(transfer.created_at)],
              ["Last change", when(transfer.updated_at)],
            ]),
          ),
          crowded ? facts : null,
        ),
      ),
    ),
    h(
      "section",
      { class: "closed out" },
      h(
        "div",
        { class: "wide two" },
        h(
          "div",
          {},
          h("h2", {}, "Transactions"),
          transaction(
            incoming ? "Bitcoin deposit" : "Stellar withdrawal call",
            transfer.source_transaction,
            transfer.source_chain,
          ),
          transaction(
            incoming ? "Stellar delivery" : "Bitcoin payout",
            transfer.destination_transaction,
            transfer.destination_chain,
          ),
          transfer.refund_transaction
            ? transaction(
                "Return",
                transfer.refund_transaction,
                transfer.source_chain,
              )
            : null,
          isHash(transfer.message_id)
            ? h(
                "p",
                { class: "small soft mt break" },
                `Id in the bridge contract: ${transfer.message_id}`,
              )
            : null,
        ),
        h(
          "div",
          {},
          h("h2", {}, "History"),
          h(
            "ol",
            { class: "history" },
            transfer.history.map((entry) =>
              h(
                "li",
                {},
                h("time", { datetime: entry.at }, when(entry.at)),
                h(
                  "div",
                  {},
                  h(
                    "p",
                    {},
                    `${describe({ direction: transfer.direction, ...entry }).title}. ${reasonText(entry.reason)}`,
                  ),
                  entry.transaction &&
                    txUrl(entry.transaction.chain, entry.transaction.hash)
                    ? h(
                        "p",
                        { class: "small" },
                        link(
                          txUrl(
                            entry.transaction.chain,
                            entry.transaction.hash,
                          ),
                          "Transaction",
                        ),
                      )
                    : null,
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  byId("again").addEventListener("click", () => {
    say("Checking");
    void run();
  });
  if (before.split("|")[0] !== String(transfer.version))
    say(`Transfer status: ${words.title}`);
}

function missing(title: string, text: string): void {
  fill(
    view,
    h(
      "section",
      { class: "closed out" },
      h(
        "div",
        { class: "wide" },
        h("h1", {}, title),
        h("p", { class: "mt-s prose" }, text),
        wayBack(null),
        h(
          "p",
          { class: "mt" },
          h("a", { href: "/activity/" }, "Find a transfer"),
        ),
      ),
    ),
  );
}

if (!/^tr_[0-9a-z]{16,40}$/.test(id)) {
  missing(
    "No transfer in this link",
    "A transfer link ends with ?id= and the transfer's id, which starts with tr_.",
  );
} else {
  run = live(
    async () => {
      const transfer = await api().getTransfer(id);
      if (transfer.next_action?.type === "claim_refund") {
        height =
          (await api().getStatus()).chains.find((c) => c.chain === BITCOIN)
            ?.height ?? null;
      }
      await settle(transfer);
      return transfer;
    },
    (reading) => {
      const { value, error } = reading;
      const unknown = error instanceof ApiError && error.status === 404;
      fill(
        byId("stale"),
        unknown
          ? null
          : reading.failingSince
            ? h(
                "div",
                { class: "closed out" },
                h(
                  "div",
                  { class: "wide" },
                  unavailable(reading, "This transfer is"),
                ),
              )
            : null,
      );
      if (unknown)
        return missing(
          "No transfer with this id",
          "Check the link. Nothing has been lost: a transfer that does not exist has moved no money.",
        );
      if (!value) {
        if (reading.failingSince)
          missing(
            "Transfer unavailable",
            `The API has not answered since ${clock(reading.failingSince)}. This page keeps trying.`,
          );
        return;
      }
      render(value);
      void instructions(value);
    },
    5000,
  );
}
