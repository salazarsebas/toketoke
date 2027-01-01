// What each state of a transfer means, in words.
import type { Transfer } from "toketoke";

import type { Tone } from "./dom.ts";
import { named } from "./problem.ts";

export interface Words {
  tone: Tone;
  title: string;
  where: string;
  next: string;
  can: string;
}

type View = Pick<Transfer, "direction" | "status" | "step" | "reason"> & {
  /** Without it, bitcoin. */
  asset?: string;
};

/** How the words name the asset of a transfer and its network. */
export interface Names {
  symbol: string;
  token: string;
  network: string;
}

const REASONS: Record<string, string> = {
  trustline_missing: "The recipient's account has not added tkBTC yet.",
  account_missing:
    "The recipient's account does not exist on Stellar testnet yet.",
  recipient_not_authorized: "The recipient is not allowed to hold tkBTC.",
  below_minimum: "What arrived is below the smallest amount the bridge moves.",
  limit_reached:
    "A limit of the bridge is used up for now. It refills with time.",
  too_old:
    "The deposit is older than the number of Bitcoin blocks within which it can be credited.",
  stopped: "Someone who watches the bridge has stopped this direction.",
  guardians_unavailable: "Not enough operators or co-signers are answering.",
  cancelled_by_sender: "The sender cancelled the withdrawal.",
  fee_wallet_empty:
    "The wallet that pays the Bitcoin network fees is empty. Nothing is lost, and it goes on once that wallet has funds.",
  fee_wallet_unread:
    "The wallet that pays the Bitcoin network fees has not been read lately.",
  bridge_unread: "The bridge contract on Stellar cannot be read.",
  light_client_behind:
    "The Bitcoin light client on Stellar lags behind Bitcoin.",
  chain_unread: "The other network or its contracts cannot be read right now.",
  fee_account_low:
    "Our account on the other network has too little to pay its fees.",
  vault_refused:
    "The vault does not pay yet, for example because its daily limit is used up.",
};

/** Where a reason of bitcoin would say something else for a vault. */
const VAULT_REASONS: Record<string, string> = {
  trustline_missing: "The recipient's account has not added the token yet.",
  recipient_not_authorized: "The recipient is not allowed to hold the token.",
  below_minimum:
    "What is at the address is below the smallest amount credited.",
  limit_reached:
    "A limit of the gateway or the vault is used up for now. It refills with time.",
  stopped: "Someone who watches the gateway has stopped this direction.",
};

const isVault = (asset: string | undefined) => !!asset && asset !== "btc";

export function reasonText(
  reason: string | null,
  state = "held",
  asset?: string,
): string {
  if (!reason) return "";
  if (isVault(asset) && Object.hasOwn(VAULT_REASONS, reason))
    return VAULT_REASONS[reason]!;
  return Object.hasOwn(REASONS, reason)
    ? REASONS[reason]!
    : `It is ${state} for a reason this page does not know${named(reason)}.`;
}

const words = (
  tone: Tone,
  title: string,
  where: string,
  next: string,
  can: string,
): Words => ({ tone, title, where, next, can });

const CLOSE = "Nothing. You can close this page: the link works on any device.";
const UNKNOWN = () =>
  words(
    "warn",
    "Unknown state",
    "This page does not know where the money is.",
    "Nothing that this page can tell you.",
    "Send nothing and sign nothing. Come back later.",
  );

/** A network with a vault. A deposit can be taken back for as long as it was not swept. */
function describeVault(view: View, { symbol, token, network }: Names): Words {
  const { direction, status, reason } = view;
  const incoming = direction === "deposit";
  const why = reasonText(reason, "held", view.asset);
  const vault = `In the vault on ${network}.`;
  switch (status) {
    case "awaiting_funds":
      return incoming
        ? words(
            "",
            `Waiting for your ${symbol}`,
            "Still in your wallet. Nothing has been seen at the address.",
            "You send it to the deposit address. We move it into the vault from there.",
            "Send the amount, or do nothing and nothing moves.",
          )
        : words(
            "",
            "Waiting for your signature",
            "Still in your Stellar account.",
            `You sign one call to the gateway contract. It burns your ${token} at once and records who is paid.`,
            "Sign, or do nothing and nothing moves. Once signed, it cannot be cancelled.",
          );
    case "confirming":
      return incoming
        ? words(
            "",
            "Seen, not final yet",
            `At your deposit address or already in the vault on ${network}.`,
            `We move it into the vault, then wait until ${network} can no longer undo that.`,
            "Nothing is needed. While it is still at the deposit address, your refund address can take it back.",
          )
        : UNKNOWN();
    case "authorizing":
      return words(
        "",
        `Guardians are checking the ${incoming ? "deposit" : "withdrawal"}`,
        incoming
          ? vault
          : `Burned on Stellar. The ${symbol} in the vault is owed to you.`,
        incoming
          ? `Operators and co-signers check it on ${network} and sign. Then ${token} is issued.`
          : "Operators and co-signers check the burn on Stellar and sign the payment.",
        CLOSE,
      );
    case "settling":
      return incoming
        ? words(
            "",
            `Issuing ${token}`,
            vault,
            "The Stellar transaction has to be final.",
            CLOSE,
          )
        : words(
            "",
            "Payment sent, not final yet",
            `Owed to you, on its way from the vault on ${network}.`,
            "It counts as delivered once it can no longer be undone.",
            CLOSE,
          );
    case "action_required":
      return words(
        "warn",
        "Your action is needed",
        incoming ? vault : "Recorded on Stellar, and owed to you.",
        reason === "trustline_missing"
          ? `Add ${token} in the recipient's wallet. The gateway then tries again on its own.`
          : "The transfer continues once this is solved.",
        why || "See below.",
      );
    case "on_hold": {
      if (incoming && reason === "below_minimum")
        return words(
          "warn",
          "Below the minimum, waiting for more",
          "At your deposit address.",
          "It moves on once at least the minimum is there.",
          "Send the rest to the same address, or take it back with your refund address.",
        );
      return words(
        "warn",
        reason === "stopped" ? "Stopped for now" : "On hold",
        incoming
          ? `At your deposit address or in the vault on ${network}.`
          : "Recorded on Stellar, and owed to you.",
        `${why} It continues when that changes.`.trim(),
        incoming
          ? "Wait. If the coins are still at the deposit address, your refund address can take them back."
          : "Wait. The amount stays owed to you.",
      );
    }
    case "refunding":
      return words(
        "warn",
        "Going back to you",
        `In a transaction on ${network} to your refund address.`,
        "It counts once it can no longer be undone.",
        CLOSE,
      );
    case "refunded":
      return words(
        "warn",
        "Returned",
        `Back at your refund address on ${network}.`,
        "Nothing. This transfer is finished.",
        "Check the return transaction below.",
      );
    case "completed":
      return words(
        "",
        `Done: ${incoming ? token : symbol} delivered`,
        incoming
          ? "In the recipient's Stellar account."
          : `At your address on ${network}.`,
        "Nothing. This transfer is finished.",
        "Check both transactions below.",
      );
    case "expired":
      return words(
        "warn",
        "Expired",
        "Nothing moved.",
        "Nothing. No funds arrived in time.",
        incoming
          ? "Start a new transfer. Do not send to the old address. If you did send, your refund address can take it back."
          : "Start a new withdrawal.",
      );
    default:
      return UNKNOWN();
  }
}

/** `names` are those of the asset when it is not bitcoin. */
export function describe(view: View, names?: Names): Words {
  const { direction, status, step, reason } = view;
  if (isVault(view.asset)) {
    const symbol = view.asset!.toUpperCase();
    return describeVault(
      view,
      names ?? { symbol, token: `tk${symbol}`, network: "its network" },
    );
  }
  const incoming = direction === "deposit";
  const w = words;
  const why = reasonText(reason);
  const vault =
    "On Bitcoin, at an address that needs both the operators and the co-signers.";
  const close = CLOSE;
  switch (status) {
    case "awaiting_funds":
      if (reason === "fee_wallet_empty")
        return w(
          "warn",
          "Do not sign yet",
          "Still in your Stellar account.",
          why,
          "Wait. This page offers the signature again as soon as it is safe.",
        );
      return incoming
        ? w(
            "",
            "Waiting for your bitcoin",
            "Still in your wallet. Nothing has been seen on Bitcoin.",
            "You send it to the deposit address. It shows up here shortly after.",
            "Send the amount, or do nothing and nothing moves.",
          )
        : w(
            "",
            "Waiting for your signature",
            "Still in your Stellar account.",
            "You sign one call to the bridge contract. It takes your tkBTC.",
            "Sign, or do nothing and nothing moves.",
          );
    case "confirming":
      return step === "seen"
        ? w(
            "",
            "Bitcoin seen, not in a block yet",
            "In a Bitcoin transaction that miners have not included yet.",
            "Once it is in a block, the confirmations are counted.",
            close,
          )
        : w(
            "",
            "Counting Bitcoin confirmations",
            vault,
            "After enough blocks the operators check it and sign.",
            close,
          );
    case "authorizing":
      if (incoming)
        return w(
          "",
          "Operators are checking the deposit",
          vault,
          "The operators sign what they see on Bitcoin, and enough of them have to agree. Then tkBTC is issued.",
          close,
        );
      if (step === "requested")
        return w(
          "",
          "Withdrawal requested",
          "Your tkBTC is held by the bridge contract. No bitcoin has moved.",
          "The bridge approves it. Large amounts wait some hours first.",
          "You can still take your tkBTC back.",
        );
      if (step === "signing")
        return w(
          "",
          "Signing the Bitcoin payment",
          "Owed to you. The payment is fixed on Stellar.",
          "Operators and co-signers sign it, then it is sent.",
          close,
        );
      return w(
        "",
        "Withdrawal approved",
        "Owed to you. The bitcoin has not left yet.",
        "Operators and co-signers sign the payment.",
        "Nothing. It can no longer be cancelled.",
      );
    case "settling":
      if (incoming)
        return w(
          "",
          "Issuing tkBTC",
          vault,
          "The Stellar transaction has to be final.",
          close,
        );
      return step === "broadcast"
        ? w(
            "",
            "Bitcoin payment sent, not in a block yet",
            "In a Bitcoin transaction that miners have not included yet.",
            "Once it is in a block, the confirmations are counted.",
            close,
          )
        : w(
            "",
            "Bitcoin payment in a block, not final yet",
            "In a Bitcoin transaction to your address.",
            "It counts as delivered after enough confirmations.",
            close,
          );
    case "action_required": {
      const next =
        reason === "trustline_missing"
          ? "Add tkBTC in the recipient's wallet. The bridge then tries again on its own, as long as the deposit is recent enough to be credited."
          : "The transfer continues once this is solved.";
      return w(
        "warn",
        "Your action is needed",
        incoming ? vault : "Held by the bridge contract.",
        next,
        why || "See below.",
      );
    }
    case "on_hold": {
      const lost =
        incoming && (reason === "below_minimum" || reason === "too_old");
      return w(
        "warn",
        lost
          ? "This deposit will not be credited"
          : reason === "stopped"
            ? "Stopped for now"
            : "On hold",
        incoming ? vault : "Held by the bridge, and recorded on Stellar.",
        lost
          ? "Your own key can take the bitcoin back once the waiting period is over."
          : `${why} It continues when that changes.`.trim(),
        lost
          ? "Keep the recovery details below. You will need them."
          : incoming
            ? "Wait. Nothing is lost."
            : step === "requested" || !step
              ? "Wait, or take your tkBTC back."
              : "Wait. The amount stays owed to you.",
      );
    }
    case "refunding":
      return w(
        "warn",
        "Going back to you",
        "In a Bitcoin transaction to your return address.",
        "It is final after enough confirmations.",
        close,
      );
    case "completed":
      return incoming
        ? w(
            "",
            "Done: tkBTC delivered",
            "In the recipient's Stellar account.",
            "Nothing. This transfer is finished.",
            "Check both transactions below.",
          )
        : w(
            "",
            "Done: bitcoin delivered",
            "At your Bitcoin address.",
            "Nothing. This transfer is finished.",
            "Check both transactions below.",
          );
    case "refunded":
      return incoming
        ? w(
            "warn",
            "Returned",
            "Back at your Bitcoin return address.",
            "Nothing. This transfer is finished.",
            "Check the return transaction below.",
          )
        : w(
            "warn",
            "Cancelled",
            "Your tkBTC is back in your Stellar account.",
            "Nothing. This transfer is finished.",
            "Start a new withdrawal if you want to.",
          );
    case "expired":
      return w(
        "warn",
        "Expired",
        "Nothing moved.",
        "Nothing. No funds arrived in time.",
        "Start a new transfer. Do not send to the old address.",
      );
    default:
      return UNKNOWN();
  }
}

/** The sender of a bitcoin withdrawal can take it back until it is approved. */
export const canCancel = (
  t: Pick<
    Transfer,
    "direction" | "status" | "step" | "destination_transaction"
  > & { asset?: string },
): boolean =>
  !isVault(t.asset) &&
  t.direction === "withdrawal" &&
  !t.destination_transaction &&
  ((t.status === "authorizing" && t.step === "requested") ||
    (t.status === "on_hold" && (t.step === null || t.step === "requested")));

export interface Step {
  /** The state as the API names it. */
  status: Transfer["status"];
  name: string;
  text: string;
  at: "done" | "now" | "later";
}

/** The way of a transfer, with the steps that the API names, in our own words. */
export function steps(
  view: View & {
    source_transaction?: unknown;
    destination_transaction?: unknown;
  },
  { symbol, token, network }: Names,
): Step[] {
  const incoming = view.direction === "deposit";
  const own = !isVault(view.asset);
  const list: [Step["status"], string, string][] = incoming
    ? [
        [
          "awaiting_funds",
          "Awaiting funds",
          `You send ${symbol} to the deposit address.`,
        ],
        [
          "confirming",
          "Confirming",
          own
            ? "Bitcoin adds blocks on top of your payment."
            : `It moves into the vault and ${network} makes that final.`,
        ],
        [
          "authorizing",
          "Authorizing",
          "Operators and co-signers check the deposit.",
        ],
        ["settling", "Settling", `${token} is issued on Stellar.`],
        ["completed", "Completed", `The recipient has the ${token}.`],
      ]
    : [
        [
          "awaiting_funds",
          "Awaiting funds",
          `You sign, and your ${token} is ${own ? "taken" : "burned"}.`,
        ],
        [
          "authorizing",
          "Authorizing",
          "Operators and co-signers check it and sign the payment.",
        ],
        ["settling", "Settling", `The payment is sent on ${network}.`],
        ["completed", "Completed", `The ${symbol} is at your address.`],
      ];
  const { status } = view;
  // A transfer that is held shows how far it came, by its transactions.
  const reached =
    status === "on_hold" || status === "action_required"
      ? view.destination_transaction
        ? "settling"
        : view.source_transaction
          ? "authorizing"
          : "awaiting_funds"
      : status === "refunding" || status === "refunded"
        ? "confirming"
        : status;
  const now = list.findIndex(([name]) => name === reached);
  return list.map(([name, label, text], i) => ({
    status: name,
    name: label,
    text,
    at:
      status === "completed" || i < now ? "done" : i === now ? "now" : "later",
  }));
}
