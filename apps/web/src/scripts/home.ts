// The home page: recent transfers, three facts and the state, all read live.
import { chains, type NetworkStatus, type Transfer } from "toketoke";

import { api } from "../lib/api.ts";
import { byId, type Child, fill, h, link, note, rows } from "../lib/dom.ts";
import { ago, clock, count, span, when } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { mark } from "../lib/marks.ts";
import { members, signerName } from "../lib/members.ts";
import { coins, type Net, net, NETWORKS } from "../lib/networks.ts";
import { verdict } from "../lib/reserve.ts";
import { describe, reasonText } from "../lib/states.ts";
import {
  amountOf,
  chainLabel,
  coin,
  explorer,
  pendingKeys,
  table,
  way,
} from "../lib/views.ts";

// Since there are several networks, a direction says which one it is about.
type Direction = NetworkStatus["directions"][number] & { asset?: string };

function recent(t: Transfer): Child {
  const [from, to] = way(t);
  const n = net(t.asset);
  return h(
    "li",
    {},
    h(
      "a",
      { href: `/transfer/?id=${encodeURIComponent(t.id)}` },
      n ? mark(n.id) : h("span"),
      h("span", {}, h("span", { class: "soft" }, "From "), from),
      h("span", { class: "end" }, amountOf(t)),
      h("span", {}, h("span", { class: "soft" }, "To "), to),
      h("span", { class: "end soft" }, ago(t.updated_at)),
      h("span"),
      h("span", { class: "soft" }, describe(t).title),
    ),
  );
}

live(
  () => api().listTransfers({ limit: 4 }),
  (reading) =>
    fill(
      byId("recent"),
      unavailable(reading, "Transfers are"),
      !reading.value
        ? null
        : reading.value.data.length
          ? h("ul", {}, reading.value.data.map(recent))
          : h(
              "div",
              { class: "empty" },
              h("p", {}, "No transfer yet. Yours can be the first."),
              h(
                "a",
                { class: "btn line slim", href: "/transfer/" },
                "Make a deposit",
              ),
            ),
    ),
  15_000,
);

live(
  () => api().listReserves(),
  ({ value, failingSince }) => {
    const covered = (value ?? []).filter(
      (r) => net(r.asset) && verdict(r) === "covered",
    ).length;
    byId("covered").textContent =
      !value || failingSince ? "unknown" : `${covered} of ${NETWORKS.length}`;
  },
  30_000,
);

function network(
  n: Net,
  directions: Direction[],
  guardians: NetworkStatus["guardians"],
  vaults: NetworkStatus["vaults"],
): Child {
  const one = (name: "deposit" | "withdrawal") => {
    const d = directions.find(
      (x) => (x.asset ?? "btc") === n.id && x.direction === name,
    );
    const label = name === "deposit" ? "Into Stellar" : "Out of Stellar";
    if (!d) return [[label, "Not offered"]] as [Child, Child][];
    const open = d.status === "open";
    const by = guardians.members.find((m) => m.account === d.stopped_by);
    return [
      [
        label,
        h(
          "span",
          { class: `badge ${open ? "ok" : "bad"}` },
          open ? "Open" : d.status === "stopped" ? "Stopped" : "Unavailable",
        ),
      ],
      ...(open
        ? [["Can move right now", `${coins(d.available)} ${n.symbol}`]]
        : [
            ["Why", reasonText(d.reason, "closed")],
            ...(d.stopped_by
              ? [
                  [
                    "Stopped by",
                    link(
                      explorer.stellar("account", d.stopped_by),
                      by ? signerName(by) : d.stopped_by.slice(0, 8),
                    ),
                  ],
                ]
              : []),
            ...(d.until ? [["Until", when(d.until)]] : []),
          ]),
      ["Largest single transfer", `${coins(d.maximum)} ${n.symbol}`],
    ] as [Child, Child][];
  };
  return h(
    "div",
    { class: "card", "data-asset": n.id },
    h("h3", {}, coin(n)),
    rows([...one("deposit"), ...one("withdrawal")]),
    pendingKeys(vaults, n),
  );
}

live(
  () => api().getStatus(),
  (reading) => {
    const { value, failingSince } = reading;
    const state = byId("state");
    if (!value) {
      byId("open").textContent = "unknown";
      return fill(state, unavailable(reading, "The state is"));
    }
    const directions = value.directions as Direction[];
    const open = NETWORKS.filter((n) => {
      const mine = directions.filter((d) => (d.asset ?? "btc") === n.id);
      return mine.length && mine.every((d) => d.status === "open");
    }).length;
    byId("open").textContent = failingSince
      ? "unknown"
      : `${open} of ${NETWORKS.length}`;
    const all =
      value.status === "operational" &&
      directions.every((d) => d.status === "open");
    fill(
      state,
      unavailable(reading, "The state is"),
      note(
        all ? "" : value.status === "down" ? "bad" : "warn",
        all ? "check" : "alert",
        h(
          "p",
          {},
          h(
            "strong",
            {},
            all
              ? "Everything is working. "
              : value.status === "down"
                ? "Not working right now. "
                : "Not everything is working. ",
          ),
          `Checked ${ago(value.checked_at)}, at ${clock(Date.parse(value.checked_at))}.`,
        ),
      ),
      h(
        "div",
        { class: "cards mt-s" },
        NETWORKS.map((n) =>
          network(n, directions, value.guardians, value.vaults),
        ),
      ),
      h(
        "details",
        { class: "mt-s" },
        h("summary", {}, "The chains and who signed lately"),
        h(
          "div",
          { class: "card mt-s" },
          table(
            "Chains",
            ["Chain", "State", "Last block or ledger", "Its age", "Read"],
            value.chains.map((c) => [
              chainLabel(c.chain),
              ["operational", "degraded", "down"].includes(c.status)
                ? c.status
                : "unknown",
              `${c.chain === chains.stellarTestnet ? "Ledger" : "Block"} ${count(c.height)}`,
              `${ago(c.block_time).replace(" ago", "")} old`,
              ago(c.observed_at),
            ]),
          ),
          value.chains
            .filter((c) => typeof c.light_client_height === "number")
            .map((c) =>
              h(
                "p",
                { class: "small soft mt-s" },
                `The Bitcoin light client on Stellar, which checks deposits, is at block ${count(c.light_client_height!)} of ${count(c.height)}.`,
              ),
            ),
        ),
        h("div", { class: "card mt-s" }, members(value.guardians, false)),
      ),
    );
  },
  10_000,
);

live(
  () => api().listRoutes({}),
  ({ value }) => {
    for (const r of value ?? []) {
      const n = net(r.asset);
      const row = document.querySelector(`tr[data-asset="${n?.id}"]`);
      if (!n || !row || r.direction !== "deposit") continue;
      row.querySelector(".min")!.textContent =
        `${coins(r.minimum)} ${n.symbol}`;
      row.querySelector(".time")!.textContent =
        `about ${span(r.estimated_seconds)}`;
    }
  },
  60_000,
);
