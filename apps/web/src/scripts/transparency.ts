import { outputScript, readVault, type Reserve } from "toketoke";

import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import { byId, copyButton, fill, h, link, note } from "../lib/dom.ts";
import { count } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { keysDiffer, members } from "../lib/members.ts";
import { LAB, NETWORK } from "../lib/network.ts";
import { coins, type Net, NETWORKS } from "../lib/networks.ts";
import { reserveView, verdict } from "../lib/reserve.ts";
import { disagreesText } from "../lib/token.ts";
import { explorer, pendingKeys, table } from "../lib/views.ts";

const { bridge, rpc, contracts, vault, recoveryKeys } = settings();
const contract = contracts.token;

/** Only what reads as a Bitcoin address: the server's text goes nowhere else. */
const addresses = (list: string[]) =>
  list.filter((a) => {
    try {
      return !!outputScript(a, NETWORK);
    } catch {
      return false;
    }
  });

for (const button of document.querySelectorAll<HTMLButtonElement>(
  "[data-pick]",
))
  button.addEventListener("click", () => {
    for (const other of document.querySelectorAll<HTMLElement>("[data-pick]"))
      other.setAttribute("aria-pressed", String(other === button));
    for (const panel of document.querySelectorAll<HTMLElement>("[data-panel]"))
      panel.hidden = panel.dataset.panel !== button.dataset.pick;
  });

/** The row of one network in the list, and the figures in its details. */
function show(n: Net, r: Reserve | undefined): void {
  const row = document.querySelector(`tr[data-asset="${n.id}"]`)!;
  const says = r ? verdict(r) : "unknown";
  row.querySelector(".held")!.textContent = r
    ? `${coins(r.locked.amount)} ${n.symbol}`
    : "unavailable";
  row.querySelector(".issued")!.textContent = r
    ? `${coins(r.issued.amount)} ${n.token}`
    : "unavailable";
  const badge = row.querySelector(".verdict")!;
  badge.textContent =
    says === "covered" ? "Covered" : says === "short" ? "Short" : "Unknown";
  badge.className = `badge verdict ${says === "covered" ? "ok" : says === "short" ? "bad" : "warn"}`;
  fill(
    document.querySelector(`[data-panel="${n.id}"] .figures-of`)!,
    r
      ? [
          n.contract && r.issued.contract !== n.contract
            ? note("bad", "stop", h("p", {}, disagreesText(n.token)))
            : null,
          reserveView(r),
        ]
      : h("p", { class: "soft" }, "The server lists no reserve for it."),
  );
}

function bitcoin(r: Reserve): void {
  const found = addresses(r.locked.addresses);
  fill(
    byId("addresses"),
    h(
      "p",
      { class: "prose mt-s" },
      LAB
        ? "Add up the unspent coins at these addresses with the lab's own node."
        : "Add up the unspent coins at these addresses with any signet node or explorer.",
    ),
    found.length
      ? table(
          "Reserve addresses",
          LAB ? ["Address"] : ["Address", "Explorer"],
          found.map((a) => [
            [h("span", { class: "mono break" }, a), " ", copyButton(a, "Copy")],
            ...(LAB ? [] : [link(explorer.bitcoin(a), "See the coins")]),
          ]),
        )
      : h(
          "p",
          { class: "soft mt-s" },
          "The API lists no reserve address right now.",
        ),
    contract
      ? h(
          "p",
          { class: "mt-s" },
          link(
            explorer.stellar("contract", contract),
            "The token contract on Stellar",
          ),
        )
      : null,
  );
}

live(
  () => api().listReserves(),
  (reading) => {
    fill(byId("stale"), unavailable(reading, "The reserves are"));
    if (!reading.value) return;
    for (const n of NETWORKS)
      show(
        n,
        reading.value.find((r) => r.asset === n.id),
      );
    const own = reading.value.find((r) => r.asset === "btc");
    if (own) bitcoin(own);
  },
  30_000,
);

/** Whether the listed keys are the ones the bridge contract has. */
function compared(
  guardians: Parameters<typeof keysDiffer>[0],
  onChain: Awaited<ReturnType<typeof readVault>> | null,
) {
  if (!onChain)
    return note(
      "warn",
      "alert",
      h(
        "p",
        {},
        "These keys are as the server reports them. They could not be compared with the bridge contract right now.",
      ),
    );
  return keysDiffer(guardians, onChain)
    ? note(
        "bad",
        "stop",
        h(
          "p",
          {},
          h("strong", {}, "These are not the keys in the bridge contract. "),
          "The server reports other signing keys than the ones that decide new deposit addresses.",
        ),
      )
    : note(
        "",
        "check",
        h("p", {}, "The signing keys match the ones in the bridge contract."),
      );
}

live(
  async () => {
    const [status, onChain] = await Promise.all([
      api().getStatus(),
      readVault(bridge, { rpc }).catch(() => null),
    ]);
    return { ...status, onChain };
  },
  (reading) => {
    for (const n of NETWORKS) {
      const slot = document.querySelector(`[data-keys="${n.id}"]`);
      if (!slot) continue;
      const vault = reading.value?.vaults?.find((v) => v.asset === n.id);
      fill(
        slot,
        pendingKeys(reading.value?.vaults, n),
        vault && vault.set > 1
          ? h(
              "p",
              { class: "small mt-s" },
              `These are the first keys of this vault. It has changed them ${vault.set === 2 ? "once" : `${vault.set - 1} times`} since, so the ones that decide now are others.`,
            )
          : null,
      );
    }
    fill(
      byId("keys"),
      unavailable(reading, "The keys are"),
      reading.value
        ? [
            compared(reading.value.guardians, reading.value.onChain),
            members(reading.value.guardians, true),
            h(
              "p",
              { class: "small soft mt-s" },
              `Guardian set ${Number(reading.value.guardians.set)}, vault version ${Number(reading.value.guardians.vault_version)}.`,
            ),
          ]
        : null,
    );
  },
  30_000,
);

fill(
  byId("recovery"),
  h(
    "h3",
    { class: "mt" },
    `Recovery holders, ${vault.recover} of ${recoveryKeys.length || 3}`,
  ),
  recoveryKeys.length
    ? table(
        "Recovery keys",
        ["Holder", "Key"],
        recoveryKeys.map((key, i) => [
          `Recovery holder ${i + 1}`,
          h("span", { class: "mono break" }, key),
        ]),
      )
    : h(
        "p",
        { class: "soft mt-s" },
        `Their keys are not published here yet. They can only move the reserve after ${count(vault.recoverAfter)} Bitcoin blocks.`,
      ),
);
