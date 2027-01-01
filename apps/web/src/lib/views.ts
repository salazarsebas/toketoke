// Pieces that more than one page shows.
import type { NetworkStatus, Transfer } from "toketoke";

import { type Child, h, note } from "./dom.ts";
import { short, when } from "./format.ts";
import { mark } from "./marks.ts";
import { LAB } from "./network.ts";
import { chainName, coins, type Net, net } from "./networks.ts";
import { describe } from "./states.ts";

export function table(
  label: string,
  head: string[],
  body: Child[][],
): HTMLElement {
  return h(
    "table",
    { class: "table stacks", role: "table", "aria-label": label },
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

export const symbol = (n: Net | undefined, text = n?.symbol) =>
  h("span", { class: `sym ${n?.id ?? ""}` }, text ?? "unknown");

/** The mark and name of an asset, with Stellar's badge for its token. */
export const coin = (n: Net, onStellar = false) =>
  h(
    "span",
    { class: "coin" },
    mark(n.id, onStellar ? "stellar" : undefined),
    symbol(n, onStellar ? n.token : n.symbol),
  );

/** "Bitcoin signet to Stellar", or the other way round. */
export const way = (
  t: Pick<Transfer, "direction" | "asset">,
): [string, string] => {
  const other = net(t.asset)?.chainName ?? "unknown chain";
  return t.direction === "deposit" ? [other, "Stellar"] : ["Stellar", other];
};

export const amountOf = (t: Transfer): string => {
  const n = net(t.asset);
  const sent = t.amounts.sent;
  if (!sent || !n) return "not seen yet";
  return `${coins(sent)} ${t.direction === "deposit" ? n.symbol : n.token}`;
};

export function transfers(list: Transfer[], empty: string): Child {
  if (!list.length) return h("p", { class: "soft mt" }, empty);
  return table(
    "Transfers",
    ["Transfer", "From and to", "State", "Amount", "Last change"],
    list.map((t) => {
      const n = net(t.asset);
      return [
        h(
          "a",
          { href: `/transfer/?id=${encodeURIComponent(t.id)}`, class: "mono" },
          short(t.id, 8),
        ),
        h(
          "span",
          { class: "coin" },
          n ? mark(n.id) : null,
          way(t).join(" to "),
        ),
        describe(t).title,
        h("span", { class: "mono" }, amountOf(t)),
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

export const chainLabel = chainName;

/** A change of a vault's keys that was signed and has not taken effect, or nothing. */
export function pendingKeys(
  vaults: NetworkStatus["vaults"] | undefined,
  n: Net,
): Child {
  const pending = vaults?.find((v) => v.asset === n.id)?.pending;
  if (!pending) return null;
  const time = pending.ready_at ? when(pending.ready_at) : null;
  return note(
    "warn",
    "alert",
    h(
      "p",
      {},
      pending.kind === "recovery"
        ? [
            h("strong", {}, `New guardians for the ${n.symbol} vault. `),
            `The recovery holders have named them. They can take over ${time ? `from ${time}` : "after a waiting period"}, unless the current guardians show before then that they are still there.`,
          ]
        : [
            h("strong", {}, `The ${n.symbol} vault is changing its keys. `),
            `The current guardians have signed for new ones, which can take over ${time ? `from ${time}` : "at any time now"}.`,
          ],
    ),
  );
}
