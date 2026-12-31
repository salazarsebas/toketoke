// Reserve, supply, what is owed and what is left over.
import type { Amount, Reserve } from "toketoke";

import { type Child, h, note, rows } from "./dom.ts";
import { ago, count } from "./format.ts";
import { coins, net } from "./networks.ts";

/** Coin and token count different decimals. Sums are made in the finer of the two. */
export function figures(r: Reserve) {
  const scale = Math.max(r.locked.amount.decimals, r.issued.amount.decimals);
  const at = ({ units, decimals }: Amount) =>
    units * 10n ** BigInt(scale - decimals);
  const locked = at(r.locked.amount);
  const issued = at(r.issued.amount);
  const owed = at(r.in_transit.withdrawals);
  const pending = at(r.in_transit.deposits);
  return {
    scale,
    locked,
    issued,
    owed,
    pending,
    surplus: locked - issued - owed - pending,
  };
}

/** "Covered" needs the server to say so and this page's own subtraction to agree. */
export function verdict(r: Reserve): "covered" | "short" | "unknown" {
  if (r.status === "short") return "short";
  return r.status === "covered" && figures(r).surplus >= 0n
    ? "covered"
    : "unknown";
}

export function reserveView(r: Reserve): Child {
  const n = net(r.asset);
  if (!n) return null;
  const f = figures(r);
  const says = verdict(r);
  const value = (units: bigint) =>
    `${coins({ units, decimals: f.scale })} ${n.symbol}`;
  const box =
    says === "covered"
      ? note(
          "",
          "check",
          h(
            "p",
            {},
            h("strong", {}, "Covered. "),
            `At least as much ${n.symbol} is held as is issued or on its way.`,
          ),
        )
      : says === "short"
        ? note(
            "bad",
            "stop",
            h(
              "p",
              {},
              h("strong", {}, "Short. "),
              `Less ${n.symbol} is held than is issued or on its way.`,
            ),
          )
        : note(
            "warn",
            "alert",
            h(
              "p",
              {},
              h("strong", {}, "Unknown. "),
              r.status === "covered"
                ? "The server says covered, but its own numbers do not add up."
                : "One side was read too long ago to compare them.",
            ),
          );
  return [
    box,
    rows(
      [
        [`Held on ${n.chainName}`, value(f.locked)],
        [`Issued as ${n.token} on Stellar testnet`, value(f.issued)],
        ["Owed: taken on Stellar, not yet paid", value(f.owed)],
        ["Received, not yet issued", value(f.pending)],
        ["Surplus: held less all of the above", value(f.surplus), "sum"],
      ],
      "mt-s",
    ),
    h(
      "p",
      { class: "small soft mt-s" },
      `Held was counted at block ${count(r.locked.height)}, ${ago(r.locked.observed_at)}. Issued was read at ledger ${count(r.issued.height)}, ${ago(r.issued.observed_at)}.`,
    ),
  ];
}
