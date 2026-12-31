import { chains, type Transfer } from "toketoke";

import { api } from "../lib/api.ts";
import { byId, fill, h, note, task } from "../lib/dom.ts";
import { clock, count } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { NETWORKS } from "../lib/networks.ts";
import { kind } from "../lib/search.ts";
import { chainLabel, transfers } from "../lib/views.ts";

const input = byId<HTMLInputElement>("q");
const found = byId("found");
const more = byId("more");
let older: Transfer[] = [];
let cursor: string | null = null;
let newest: Transfer[] = [];

const show = () => {
  const ids = new Set(newest.map((t) => t.id));
  fill(
    byId("list"),
    transfers(
      [...newest, ...older.filter((t) => !ids.has(t.id))],
      "No transfer yet.",
    ),
    h(
      "p",
      { class: "small soft mt-s" },
      "A transfer is listed once something has arrived for it. Until then, open it by its link or its id.",
    ),
  );
  more.hidden = !cursor;
};

live(
  () => api().listTransfers({ limit: 20 }),
  (reading) => {
    fill(byId("stale"), unavailable(reading, "Transfers are"));
    if (!reading.value)
      return void (reading.failingSince && fill(byId("list")));
    newest = reading.value.data;
    if (!older.length) cursor = reading.value.next_cursor;
    show();
  },
);

more.querySelector("button")!.addEventListener(
  "click",
  task(async () => {
    if (!cursor) return;
    try {
      const page = await api().listTransfers({ limit: 20, cursor });
      older = [...older, ...page.data];
      cursor = page.next_cursor;
      show();
    } catch {
      fill(
        byId("stale"),
        note(
          "warn",
          "alert",
          h("p", {}, "Older transfers are unavailable right now. Try again."),
        ),
      );
    }
  }),
);

async function search(): Promise<void> {
  const v = input.value.trim();
  const what = kind(v);
  if (!what)
    return fill(
      found,
      note(
        "bad",
        "stop",
        h(
          "p",
          {},
          "That is not a transfer id (tr_…), an address, or a 64 character transaction hash.",
        ),
      ),
    );
  if (what === "id")
    return location.assign(`/transfer/?id=${encodeURIComponent(v)}`);
  fill(found, h("p", { class: "soft mt" }, "Searching…"));
  try {
    if (what === "address") {
      const page = await api().listTransfers({ address: v, limit: 50 });
      return fill(
        found,
        transfers(page.data, "No transfer touches this address."),
      );
    }
    // Solana's signatures tell capitals apart, the hex hashes do not.
    const hex = /^(0x)?[0-9a-fA-F]+$/.test(v);
    const hash = hex ? v.toLowerCase() : v;
    const asked = [
      ...NETWORKS.filter((n) => hex !== (n.route?.kind === "solana")).map(
        (n) => n.chain,
      ),
      ...(/^[0-9a-f]{64}$/.test(hash) ? [chains.stellarTestnet] : []),
    ];
    const answers = await Promise.all(
      asked.map((c) => api().lookupTransaction(c, hash)),
    );
    const list = answers.flatMap((a) => a.transfers);
    if (list.length) return fill(found, transfers(list, ""));
    const unrelated = answers.find((a) => a.result === "unrelated");
    return fill(
      found,
      note(
        "",
        "info",
        h(
          "p",
          {},
          unrelated
            ? `This transaction is on ${chainLabel(unrelated.chain)} and belongs to no transfer.`
            : "Not seen on any chain yet. A new transaction takes a moment to show up.",
        ),
        h(
          "p",
          {},
          answers
            .map(
              (a) =>
                `${chainLabel(a.chain)} read up to ${count(a.chain_height)}`,
            )
            .join(". "),
          ".",
        ),
      ),
    );
  } catch {
    fill(
      found,
      note(
        "warn",
        "alert",
        h(
          "p",
          {},
          `Search is unavailable since ${clock(Date.now())}. Try again.`,
        ),
      ),
    );
  }
}

byId<HTMLFormElement>("search").addEventListener("submit", (event) => {
  event.preventDefault();
  void search();
});
const asked = new URLSearchParams(location.search).get("q");
if (asked) {
  input.value = asked;
  void search();
}
