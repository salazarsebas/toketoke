// Reserve, supply, what is owed and what is left over.
import type { Reserve } from "toketoke";

import { amount, type Child, h, note, rows } from "./dom.ts";
import { ago, btc, count, fixed, sats } from "./format.ts";
import { BITCOIN_NAME } from "./network.ts";

export function figures(r: Reserve) {
  const locked = sats(r.locked.amount);
  const issued = sats(r.issued.amount);
  const owed = sats(r.in_transit.withdrawals);
  const pending = sats(r.in_transit.deposits);
  return {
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
  const f = figures(r);
  const says = verdict(r);
  const box =
    says === "covered"
      ? note(
          "",
          "check",
          h(
            "p",
            {},
            h("strong", {}, "Covered. "),
            "At least as much bitcoin is held as is issued or on its way.",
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
              "Less bitcoin is held than is issued or on its way.",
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
    h("h2", {}, "Reserve and supply"),
    h(
      "div",
      { class: "two" },
      h(
        "div",
        {},
        h("p", { class: "cap soft" }, `Held on ${BITCOIN_NAME}`),
        amount(fixed(r.locked.amount), "BTC"),
        h(
          "p",
          { class: "small soft mt-s" },
          `Counted at block ${count(r.locked.height)}, ${ago(r.locked.observed_at)}.`,
        ),
      ),
      h(
        "div",
        {},
        h("p", { class: "cap soft" }, "Issued on Stellar testnet"),
        amount(fixed(r.issued.amount), "tkBTC"),
        h(
          "p",
          { class: "small soft mt-s" },
          `Read at ledger ${count(r.issued.height)}, ${ago(r.issued.observed_at)}.`,
        ),
      ),
    ),
    box,
    h(
      "div",
      { class: "mt" },
      rows([
        ["Held", `${fixed(btc(f.locked))} BTC`],
        ["Issued as tkBTC", `${fixed(btc(f.issued))} BTC`],
        ["Owed: taken on Stellar, not yet paid", `${fixed(btc(f.owed))} BTC`],
        ["Received, not yet issued", `${fixed(btc(f.pending))} BTC`],
        [
          "Surplus: held less all of the above",
          `${fixed(btc(f.surplus))} BTC`,
          "sum",
        ],
      ]),
    ),
  ];
}
