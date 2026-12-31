// Pieces that more than one page shows.
import { chains, type Transfer } from "toketoke";

import { type Child, h } from "./dom.ts";
import { fixed, short, when } from "./format.ts";
import { BITCOIN, BITCOIN_NAME, LAB } from "./network.ts";
import { describe } from "./states.ts";

export function table(
  label: string,
  head: string[],
  body: Child[][],
): HTMLElement {
  return h(
    "table",
    { class: "ledger stacks mt", role: "table", "aria-label": label },
    h(
      "thead",
      { role: "rowgroup" },
      h(
        "tr",
        { role: "row" },
        head.map((t) => h("th", { role: "columnheader", scope: "col" }, t)),
      ),
    ),
    h(
      "tbody",
      { role: "rowgroup" },
      body.map((cells) =>
        h(
          "tr",
          { role: "row" },
          cells.map((cell, i) =>
            i
              ? h(
                  "td",
                  { role: "cell", "data-th": head[i] },
                  h("span", {}, cell),
                )
              : h("th", { role: "rowheader", scope: "row" }, cell),
          ),
        ),
      ),
    ),
  );
}

export function transfers(list: Transfer[], empty: string): Child {
  if (!list.length) return h("p", { class: "soft mt" }, empty);
  return table(
    "Transfers",
    ["Transfer", "Direction", "State", "Amount", "Last change"],
    list.map((t) => {
      const incoming = t.direction === "deposit";
      const sent = t.amounts.sent;
      return [
        h(
          "a",
          { href: `/transfer/?id=${encodeURIComponent(t.id)}`, class: "mono" },
          short(t.id, 8),
        ),
        incoming ? "Bitcoin to Stellar" : "Stellar to Bitcoin",
        describe(t).title,
        sent ? `${fixed(sent)} ${incoming ? "BTC" : "tkBTC"}` : "not seen yet",
        when(t.updated_at),
      ];
    }),
  );
}

export const explorer = {
  stellar: (kind: "account" | "contract" | "asset", id: string) =>
    `https://stellar.expert/explorer/testnet/${kind}/${id}`,
  // The lab's chain has no explorer.
  bitcoin: (address: string) =>
    LAB ? null : `https://mempool.space/signet/address/${address}`,
};

export const chainLabel = (chain: string) =>
  chain === BITCOIN
    ? BITCOIN_NAME
    : chain === chains.stellarTestnet
      ? "Stellar testnet"
      : "unknown chain";
