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
import { mark } from "../lib/marks.ts";
import { BITCOIN, LAB } from "../lib/network.ts";
import {
  chainName,
  coins as inFull,
  isTxOn,
  type Net,
  net,
} from "../lib/networks.ts";
import {
  type Recovery,
  recoveryFile,
  serverRecovery,
} from "../lib/recovery.ts";
import { signPanel } from "../lib/sign-panel.ts";
import { canCancel, describe, reasonText, steps } from "../lib/states.ts";
import { keep, load, pending, save } from "../lib/store.ts";
import { disagreesText, pinned } from "../lib/token.ts";
import { connectWallet } from "../lib/wallet.ts";
import { saveWayButton, takeBack } from "../lib/way-back.ts";

const id = new URLSearchParams(location.search).get("id") ?? "";
// The card of the form becomes the transfer.
byId("make").hidden = true;
byId("follow").hidden = false;
const view = byId("view");

/** The asset of the transfer on the page, set before anything is drawn. */
let asset: Net;

const shortName = () => asset.chainName.split(" ")[0]!;

/** A transaction id that can be shown and copied. */
const readable = (chain: string, hash: string): string | null =>
  (
    asset.route && chain === asset.chain
      ? isTxOn(asset.route, hash)
      : isHash(hash)
  )
    ? hash
    : null;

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
    } else if (checked?.type === "send_to_vault") {
      const { refund, address } = checked;
      save(id, {
        ...saved,
        way: {
          address: saved.request.refund_address!,
          inner: refund.inner,
          deposit: address,
          call: refund.call,
        },
      });
    }
  } catch (error) {
    const { problemText } = await import("../lib/problem.ts");
    checkFailed = problemText(error);
  }
  checkingInstructions = false;
  shown = "";
  render(transfer);
}

async function qr(
  text: string,
  label: string,
  target: HTMLElement,
): Promise<void> {
  const { toCanvas } = await import("qrcode");
  const canvas = h("canvas", { role: "img", "aria-label": label });
  await toCanvas(canvas, text, {
    margin: 0,
    width: 320,
    color: { dark: "#0A2E38", light: "#FFFFFF" },
  });
  fill(target, canvas);
}

/** Groups of four, with the first and last in bold, so that a person can compare them. */
function spaced(address: string): HTMLElement {
  const groups = address.match(/^0x|.{1,4}/g) ?? [];
  const first = groups[0] === "0x" ? 1 : 0;
  return h(
    "p",
    { class: "full-addr mt-s", id: "address", "aria-label": address },
    groups.map((g, i) => [
      i === first || i === groups.length - 1 ? h("b", {}, g) : g,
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

/** The QR code, the amount and the address, each with a way to copy it. */
function payment(
  address: string,
  value: string,
  code: string,
  label: string,
): Child {
  const picture = h("div", { class: "qr" });
  void qr(code, label, picture);
  return h(
    "div",
    { class: "give mt" },
    picture,
    h(
      "div",
      {},
      h("p", { class: "label soft" }, "Amount"),
      h("p", { class: "figure" }, `${value} ${asset.symbol}`),
      h("p", {}, copyButton(value, "Copy amount")),
      h(
        "p",
        { class: "label soft mt-s" },
        `To this ${asset.chainName} address`,
      ),
      spaced(address),
      h("p", {}, copyButton(address, "Copy address")),
    ),
  );
}

/** A vault: says what this address does, and how coins come back, before anything is sent. */
function vaultPanel(recipient: string): Child {
  if (checked?.type !== "send_to_vault") return null;
  const way = load(id)?.way;
  const { symbol, token, chainName: network } = asset;
  const value = inFull(checked.amount);
  return h(
    "div",
    { class: "pay" },
    h("h2", { class: "h3" }, `Send ${symbol} on ${network}`),
    payment(
      checked.address,
      value,
      checked.address,
      "QR code with the deposit address",
    ),
    note(
      "",
      "check",
      h(
        "p",
        {},
        "Computed in your browser from the vault this site was built for and checked against the gateway on Stellar. It matches what the server sent.",
      ),
    ),
    note(
      "warn",
      "alert",
      h(
        "p",
        {},
        h("strong", {}, "This address belongs to this transfer. "),
        `What arrives there becomes ${token} for ${short(recipient)}${checked.memo === null ? "" : `, memo ${checked.memo}`}.`,
      ),
      h(
        "p",
        {},
        `Send at least ${inFull(checked.minimum)} ${symbol}. Less waits at the address until more arrives.`,
      ),
      h(
        "p",
        {},
        h("strong", {}, `Send only ${symbol}, and only on ${network}. `),
        "These coins have no value.",
      ),
    ),
    way
      ? h(
          "div",
          { class: "mt-s" },
          h(
            "p",
            { class: "small" },
            `Until the coins are moved into the vault, your refund address ${short(way.address)} can take them back. This browser keeps what that needs. Save the file too, in case it forgets.`,
          ),
          saveWayButton(asset.id, way),
        )
      : null,
  );
}

function depositPanel(): Child {
  if (checked?.type !== "send_to_address") return null;
  const value = fixed(checked.amount);
  return h(
    "div",
    { class: "pay" },
    h("h2", { class: "h3" }, "Send exactly this amount"),
    payment(
      checked.address,
      value,
      `bitcoin:${checked.address}?amount=${value}`,
      "QR code with the deposit address and amount",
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
  const { symbol, token, route } = asset;
  const network = shortName();
  const contract = route ? "gateway" : "bridge";
  return [
    lostNote(name),
    signPanel({
      title: "You are about to sign",
      what: [
        ["Contract call", `${contract}.${call.function}`],
        [route ? "Gateway contract" : "Bridge contract", call.contract],
        ["From your account", sender],
        [route ? "Amount burned" : "Amount taken", `${fixed(amount)} ${token}`],
        [route ? `Paid to on ${network}` : "Bitcoin paid to", recipient],
      ],
      reported: [
        ["Fee, from that amount", `${inFull(transfer.amounts.fee)} ${symbol}`],
        ["You receive", `${inFull(transfer.amounts.expected)} ${symbol}`],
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

function trustPanel(account: string, reference: string): Child {
  const ours = pinned(asset.id);
  if (!ours || reference !== ours.reference)
    return note("bad", "stop", h("p", {}, disagreesText(asset.token)));
  const name = `trust:${account}:${asset.id}`;
  if (pending(name)) return sentNote(name, "Stellar has your transaction. ");
  if (added)
    return note(
      "",
      "check",
      h("p", {}, `${ours.code} added. The transfer goes on by itself.`),
    );
  return [
    lostNote(name),
    signPanel({
      title: `Add ${ours.code}, then it tries again`,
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
          say(`${ours.code} added`);
        }),
    }),
  ];
}

/** Asks Stellar about what was sent and is not yet known to have arrived. */
async function settle(transfer: TransferDetail): Promise<void> {
  const names = [`sent:${id}`, `cancelled:${id}`];
  if (transfer.next_action?.type === "add_trustline")
    names.push(`trust:${transfer.next_action.account}:${asset.id}`);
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
      ? [depositPanel(), vaultPanel(transfer.recipient), signing(transfer)]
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
    !asset.route &&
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
  parts.push(vaultWayBack(transfer), cancelPanel(transfer));
  return parts;
}

/** For as long as a deposit to a vault may still be at its address. */
function vaultWayBack(transfer: TransferDetail): Child {
  if (!asset.route || transfer.direction !== "deposit") return null;
  const { status, refundable } = transfer;
  if (status === "completed" || status === "refunded") return null;
  const way = load(id)?.way;
  // An address that was paid late or twice is still the refund address's to empty.
  const open =
    refundable || status === "expired" || status === "awaiting_funds";
  if (!open) return null;
  if (!way)
    return h(
      "p",
      { class: "small soft mt-s" },
      "The way back of this deposit is in the browser that created it, and in the file saved there.",
    );
  return takeBack(asset, way, {
    expanded: ["on_hold", "action_required", "expired"].includes(status),
    withSave: !(status === "awaiting_funds" && checked),
    whileBusy,
  });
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
      class: "blocks mt",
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
  const hash = readable(tx.chain, tx.hash);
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

function historyList(transfer: TransferDetail): Child {
  return h(
    "ol",
    { class: "history" },
    transfer.history.map((entry) => {
      const at = entry.transaction;
      const url = at ? txUrl(at.chain, at.hash) : null;
      const title = describe(
        { direction: transfer.direction, asset: asset.id, ...entry },
        names(),
      ).title;
      return h(
        "li",
        {},
        h("time", { datetime: entry.at }, when(entry.at)),
        h(
          "div",
          {},
          h("p", {}, `${title}. ${reasonText(entry.reason, "held", asset.id)}`),
          url ? h("p", { class: "small" }, link(url, "Transaction")) : null,
        ),
      );
    }),
  );
}

const names = () => ({
  symbol: asset.symbol,
  token: asset.token,
  network: asset.chainName,
});

/** Bitcoin and a deposit to a vault have an address for the way back; a withdrawal, who sent it. */
function wayOrSender(
  transfer: TransferDetail,
  asked: string | undefined,
): [Child, Child][] {
  if (
    transfer.refund_address &&
    (!asset.route || transfer.direction === "deposit")
  )
    return [
      [
        transfer.direction === "deposit"
          ? "If it cannot finish"
          : "Cancelled tkBTC goes to",
        address(asked ?? transfer.refund_address),
      ],
    ];
  return transfer.sender ? [["Sender", address(transfer.sender)]] : [];
}

/** The way of the transfer: the steps the API names, and which one it is at. */
function way(transfer: TransferDetail): Child {
  const held =
    transfer.status === "on_hold" || transfer.status === "action_required";
  const list = steps(transfer, names());
  const now = list.findIndex((s) => s.at === "now");
  return h(
    "div",
    { class: "way" },
    now < 0
      ? null
      : h(
          "p",
          { class: "label soft", id: "status-tag" },
          `Step ${now + 1} of ${list.length}`,
        ),
    h(
      "ol",
      { class: "track" },
      list.map((s) => {
        const state =
          s.at === "done"
            ? "done"
            : s.at === "later"
              ? "to come"
              : held
                ? "held here"
                : "now";
        return h(
          "li",
          {
            class: held && s.at === "now" ? "now held" : s.at,
            "aria-current": s.at === "now" ? "step" : null,
          },
          h("p", { class: "label" }, s.name, h("span", {}, state)),
          h("p", { class: "small soft" }, s.text),
        );
      }),
    ),
  );
}

function render(transfer: TransferDetail): void {
  if (busy) return;
  const account =
    transfer.next_action?.type === "add_trustline"
      ? transfer.next_action.account
      : "";
  const signed = [
    `sent:${id}`,
    `cancelled:${id}`,
    `trust:${account}:${asset.id}`,
  ].map((name) => [pending(name), lost.has(name)]);
  const key = `${transfer.version}|${transfer.source_transaction?.confirmations}|${transfer.destination_transaction?.confirmations}|${height}|${JSON.stringify(signed)}`;
  if (key === shown) return;
  const before = shown;
  shown = key;
  const words = describe(transfer, names());
  const incoming = transfer.direction === "deposit";
  const done = transfer.status === "completed";
  const sent = transfer.amounts.sent;
  const got = transfer.amounts.received ?? transfer.amounts.expected;
  const [fromUnit, toUnit] = incoming
    ? [asset.symbol, asset.token]
    : [asset.token, asset.symbol];
  // What the person asked to send, when nothing has been seen yet and this browser made the request.
  const request = load(id)?.request;
  const leaving = sent ?? request?.amount ?? null;
  const badge: [string, string] = done
    ? ["ok", "completed"]
    : transfer.status === "expired" || transfer.status === "refunded"
      ? ["", transfer.status]
      : words.tone
        ? ["warn", transfer.status.replace("_", " ")]
        : ["", transfer.status.replace("_", " ")];
  document.title = `${words.title} | toketoke`;

  const side = (chain: string, direction: string, value: Child) =>
    h(
      "div",
      { class: "leg" },
      mark(asset.id, chain === chains.stellarTestnet ? "stellar" : undefined),
      h("p", { class: "soft small" }, `${direction} ${chainName(chain)}`),
      h("p", { class: "figure" }, value),
    );

  fill(
    view,
    h(
      "div",
      { class: "xf" },
      h(
        "div",
        { class: "card xf-main" },
        h(
          "div",
          { class: "card-head" },
          h(
            "span",
            {},
            `${incoming ? "Deposit" : "Withdrawal"} of ${asset.symbol}`,
          ),
          h("span", { class: `badge ${badge[0]}` }, badge[1]),
        ),
        h("h1", { class: "h2" }, words.title),
        transfer.reason
          ? h(
              "p",
              { class: "soft" },
              reasonText(transfer.reason, "held", asset.id),
            )
          : null,
        h(
          "div",
          { class: "legs" },
          side(
            transfer.source_chain,
            "Leaves",
            leaving ? `${inFull(leaving)} ${fromUnit}` : "nothing seen yet",
          ),
          side(
            transfer.destination_chain,
            done ? "Delivered to" : "Arrives on",
            h(
              "span",
              { class: done ? null : "soft" },
              `${inFull(got)} ${toUnit}`,
            ),
          ),
        ),
        confirmations(
          incoming
            ? transfer.source_transaction
            : transfer.destination_transaction,
        ),
        h("div", { class: "acting" }, actions(transfer)),
        way(transfer),
      ),
      h(
        "div",
        { class: "xf-side" },
        h(
          "section",
          { class: "card answers" },
          h("h2", { class: "label" }, "Where the money is"),
          h("p", {}, words.where),
          h("h2", { class: "label" }, "What happens next"),
          h("p", {}, words.next),
          h("h2", { class: "label" }, "What you can do"),
          h("p", {}, words.can),
        ),
        h(
          "button",
          { type: "button", class: "btn line full", id: "again" },
          "Check again now",
        ),
        h(
          "p",
          { class: "links" },
          copyButton(location.href, "Copy link"),
          h("a", { href: "/activity/" }, "All transfers"),
        ),
        h(
          "p",
          { class: "hint soft" },
          LAB
            ? "This state comes from the toketoke server. Check transaction ids on your own chain or a public explorer."
            : "This state comes from the toketoke server. The transaction links lead to public explorers, where you can check it.",
        ),
      ),
    ),
    h(
      "div",
      { class: "xf-more" },
      h(
        "section",
        { class: "card" },
        h("h2", { class: "h3" }, "Details"),
        rows([
          ["Transfer", h("span", { class: "break" }, id)],
          ["Recipient", address(request?.recipient ?? transfer.recipient)],
          ["Fee", `${inFull(transfer.amounts.fee)} ${toUnit}`],
          ...wayOrSender(transfer, request?.refund_address),
          ...(request?.memo
            ? [["Memo", request.memo] satisfies [Child, Child]]
            : []),
          [
            "Estimated finish",
            transfer.estimated_completion_at && !transfer.final
              ? when(transfer.estimated_completion_at)
              : "no estimate",
          ],
          ["Created", when(transfer.created_at)],
          ["Last change", when(transfer.updated_at)],
        ]),
        h("h2", { class: "h3 mt" }, "History"),
        historyList(transfer),
      ),
      h(
        "section",
        { class: "card" },
        h("h2", { class: "h3" }, "Transactions"),
        transaction(
          incoming ? `${shortName()} deposit` : "Stellar withdrawal call",
          transfer.source_transaction,
          transfer.source_chain,
        ),
        transaction(
          incoming ? "Stellar delivery" : `${shortName()} payout`,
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
              `Id in the ${asset.route ? "gateway" : "bridge"} contract: ${transfer.message_id}`,
            )
          : null,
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
      "div",
      { class: "card" },
      h(
        "div",
        {},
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
      const coin = net(transfer.asset);
      if (coin) {
        asset = coin;
        await settle(transfer);
      }
      return transfer;
    },
    (reading) => {
      const { value, error } = reading;
      const unknown = error instanceof ApiError && error.status === 404;
      fill(
        byId("stale"),
        unknown || !reading.failingSince
          ? null
          : unavailable(reading, "This transfer is"),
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
      const coin = net(value.asset);
      if (!coin)
        return missing(
          "An asset this page does not know",
          "This transfer is of an asset this site was not built for. Send nothing and sign nothing.",
        );
      asset = coin;
      render(value);
      void instructions(value);
    },
    5000,
  );
}
