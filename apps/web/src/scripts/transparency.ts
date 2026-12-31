import { outputScript, readVault } from "toketoke";

import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import { byId, copyButton, fill, h, link, note } from "../lib/dom.ts";
import { count } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { keysDiffer, members } from "../lib/members.ts";
import { LAB, NETWORK } from "../lib/network.ts";
import { reserveView } from "../lib/reserve.ts";
import { DISAGREES } from "../lib/token.ts";
import { explorer, table } from "../lib/views.ts";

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

live(
  () => api().listReserves(),
  (reading) => {
    fill(
      byId("reserve"),
      unavailable(reading, "The reserve is"),
      (reading.value ?? []).map((r) => [
        reserveView(r),
        h("h2", { class: "mt" }, "Where the coins are"),
        h(
          "p",
          { class: "prose" },
          LAB
            ? "Add up the unspent coins at these addresses with the lab's own node."
            : "Add up the unspent coins at these addresses with any signet node or explorer.",
        ),
        addresses(r.locked.addresses).length
          ? table(
              "Reserve addresses",
              LAB ? ["Address"] : ["Address", "Explorer"],
              addresses(r.locked.addresses).map((a) => [
                [
                  h("span", { class: "mono break" }, a),
                  " ",
                  copyButton(a, "Copy"),
                ],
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
        contract && r.issued.contract !== contract
          ? note("bad", "stop", h("p", {}, DISAGREES))
          : null,
      ]),
    );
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
