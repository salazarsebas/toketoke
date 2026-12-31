import { api } from "../lib/api.ts";
import { byId, fill, h, note } from "../lib/dom.ts";
import { fixed } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { NETWORK_LABEL } from "../lib/network.ts";
import { DISAGREES, disagrees, judge, pinned } from "../lib/token.ts";
import { table } from "../lib/views.ts";

const input = byId<HTMLInputElement>("real");
const ours = pinned();

function check(): void {
  const slot = byId("real-note");
  const field = byId("real-field");
  const answer = !input.value.trim()
    ? null
    : ours
      ? judge(input.value, ours)
      : {
          ok: false,
          text: "This site was built without a token, so nothing can be compared.",
        };
  field.classList.toggle("bad", answer?.ok === false);
  input.setAttribute("aria-invalid", String(answer?.ok === false));
  fill(
    slot,
    answer
      ? note(
          answer.ok ? "" : "bad",
          answer.ok ? "check" : "stop",
          h("p", {}, answer.text),
        )
      : null,
  );
}
input.addEventListener("input", check);

live(
  async () => {
    const [assets, reserves] = await Promise.all([
      api().listAssets(),
      api()
        .listReserves()
        .catch(() => null),
    ]);
    return { assets, reserves };
  },
  (reading) => {
    const { value } = reading;
    const reserve = value?.reserves?.find((r) => r.asset === "btc");
    fill(
      byId("assets"),
      unavailable(reading, "The assets are"),
      value && ours && disagrees(value.assets, ours.reference, ours.contract)
        ? note("bad", "stop", h("p", {}, DISAGREES))
        : null,
      ours
        ? table(
            "Assets",
            ["Asset", "Stands for", "Held on Bitcoin", "Issued on Stellar"],
            [
              [
                h("a", { href: "/assets/tkbtc/" }, ours.code),
                `Bitcoin (BTC) on ${NETWORK_LABEL}`,
                reserve ? `${fixed(reserve.locked.amount)} BTC` : "unavailable",
                reserve
                  ? `${fixed(reserve.issued.amount)} ${ours.code}`
                  : "unavailable",
              ],
            ],
          )
        : h("p", { class: "soft" }, "This site lists no token."),
    );
  },
  30_000,
);
