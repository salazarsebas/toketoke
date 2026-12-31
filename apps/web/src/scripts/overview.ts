import { chains, type NetworkStatus } from "toketoke";

import { api } from "../lib/api.ts";
import { byId, type Child, fill, h, link, note, rows } from "../lib/dom.ts";
import { ago, clock, count, fixed, short, when } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { members, signerName } from "../lib/members.ts";
import { reserveView } from "../lib/reserve.ts";
import { reasonText } from "../lib/states.ts";
import { chainLabel, explorer, table, transfers } from "../lib/views.ts";

type Direction = NetworkStatus["directions"][number];

function watcher(
  account: string,
  guardians: NetworkStatus["guardians"],
): Child {
  const member = guardians.members.find((m) => m.account === account);
  return member ? signerName(member) : short(account);
}

function direction(d: Direction, guardians: NetworkStatus["guardians"]): Child {
  const name =
    d.direction === "deposit" ? "Bitcoin to Stellar" : "Stellar to Bitcoin";
  const open = d.status === "open";
  const title = open
    ? "Open"
    : d.status === "stopped"
      ? "Stopped"
      : "Unavailable";
  return h(
    "div",
    { class: `panel ${open ? "" : d.status === "stopped" ? "bad" : "warn"}` },
    h("h2", { class: "h3" }, `${name}: ${title}`),
    rows(
      [
        ["Since", d.since ? when(d.since) : "not reported"],
        ...(open
          ? []
          : ([
              ["Why", reasonText(d.reason, "closed")],
              ["What to do", "Send nothing this way until it opens."],
            ] as [Child, Child][])),
        ...(d.status === "stopped"
          ? ([
              [
                "Stopped by",
                d.stopped_by
                  ? link(
                      explorer.stellar("account", d.stopped_by),
                      watcher(d.stopped_by, guardians),
                    )
                  : "not reported",
              ],
              [
                "Until",
                d.until
                  ? when(d.until)
                  : d.direction === "deposit"
                    ? "the council resumes it"
                    : "not reported",
              ],
            ] as [Child, Child][])
          : []),
        ...(open
          ? ([["Can move right now", `${fixed(d.available)} BTC`]] as [
              Child,
              Child,
            ][])
          : []),
        ["Largest single transfer", `${fixed(d.maximum)} BTC`],
        ...(d.total_remaining
          ? ([
              [
                "Left that can ever be issued",
                `${fixed(d.total_remaining)} BTC`,
              ],
            ] as [Child, Child][])
          : []),
      ],
      "plain",
    ),
  );
}

live(
  () => api().getStatus(),
  (reading) => {
    const { value } = reading;
    const state = byId("state");
    const signers = byId("signers");
    if (!value) {
      fill(state, unavailable(reading, "The state is"));
      fill(signers, h("p", { class: "soft" }, "The signers are unavailable."));
      return;
    }
    const all =
      value.status === "operational" &&
      value.directions.every((d) => d.status === "open");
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
        { class: "two mt" },
        value.directions.map((d) => direction(d, value.guardians)),
      ),
      h("h2", { class: "mt" }, "The two chains"),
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
    );
    fill(
      signers,
      h("h2", {}, "Who signed lately"),
      members(value.guardians, false),
    );
  },
  10_000,
);

live(
  () => api().listReserves(),
  (reading) => {
    fill(
      byId("reserve"),
      unavailable(reading, "The reserve is"),
      reading.value ? reading.value.map(reserveView) : null,
      reading.value
        ? h(
            "p",
            { class: "mt-s" },
            h("a", { href: "/transparency/" }, "Addresses and keys"),
          )
        : null,
    );
  },
  30_000,
);

live(
  () => api().listTransfers({ limit: 8 }),
  (reading) =>
    fill(
      byId("recent"),
      unavailable(reading, "Transfers are"),
      reading.value ? transfers(reading.value.data, "No transfer yet.") : null,
    ),
  15_000,
);
