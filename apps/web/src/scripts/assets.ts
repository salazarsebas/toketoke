import { api } from "../lib/api.ts";
import { byId, fill, h, note } from "../lib/dom.ts";
import { live, unavailable } from "../lib/live.ts";
import { coins, NETWORKS } from "../lib/networks.ts";
import { disagrees, disagreesText, judge, pinned } from "../lib/token.ts";

const input = byId<HTMLInputElement>("real");
const ours = NETWORKS.flatMap((n) => pinned(n.id) ?? []);

function check(): void {
  const slot = byId("real-note");
  const field = byId("real-field");
  const answer = !input.value.trim()
    ? null
    : ours.length
      ? judge(input.value, ...ours)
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
    fill(
      byId("assets"),
      unavailable(reading, "The assets are"),
      NETWORKS.map((n) => {
        const t = pinned(n.id);
        return value &&
          t &&
          disagrees(value.assets, t.reference, t.contract, n.id)
          ? note("bad", "stop", h("p", {}, disagreesText(n.token)))
          : null;
      }),
    );
    for (const n of NETWORKS) {
      const reserve = value?.reserves?.find((r) => r.asset === n.id);
      const row = document.querySelector(`tr[data-asset="${n.id}"]`)!;
      row.querySelector(".held")!.textContent = reserve
        ? `${coins(reserve.locked.amount)} ${n.symbol}`
        : "unavailable";
      row.querySelector(".issued")!.textContent = reserve
        ? `${coins(reserve.issued.amount)} ${n.token}`
        : "unavailable";
    }
  },
  30_000,
);
