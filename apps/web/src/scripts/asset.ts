import { api } from "../lib/api.ts";
import { byId, copyButton, fill, h, link, note, rows } from "../lib/dom.ts";
import { fixed, percent } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { DISAGREES, disagrees, pinned } from "../lib/token.ts";
import { explorer } from "../lib/views.ts";

const address = (value: string) => [
  h("span", { class: "mono break" }, value),
  h("br"),
  copyButton(value, "Copy"),
];

const t = pinned();

live(
  async () => {
    const [assets, reserves] = await Promise.all([
      api().listAssets(),
      api()
        .listReserves()
        .catch(() => null),
    ]);
    return { assets, reserve: reserves?.[0] ?? null };
  },
  (reading) => {
    const { value } = reading;
    fill(
      byId("token"),
      unavailable(reading, "The supply is"),
      t
        ? [
            value && disagrees(value.assets, t.reference, t.contract)
              ? note("bad", "stop", h("p", {}, DISAGREES))
              : null,
            h("h2", {}, "The token"),
            rows([
              ["Code", t.code],
              ["Issuer", address(t.issuer)],
              ["Token contract", address(t.contract)],
              ["Decimals", String(t.decimals)],
              [
                "Supply",
                value?.reserve
                  ? `${fixed(value.reserve.issued.amount)} ${t.code}`
                  : "unavailable",
              ],
            ]),
            h(
              "p",
              { class: "mt-s" },
              link(
                explorer.stellar("asset", `${t.code}-${t.issuer}`),
                "See it in an explorer",
              ),
            ),
            h("h2", { class: "mt" }, "To hold it"),
            h(
              "p",
              { class: "prose" },
              "An account on Stellar has to accept a token before it can receive it. This is called a trustline. Add it in your wallet with the code and issuer above. Stellar locks 0.5 XLM while you hold it.",
            ),
          ]
        : null,
    );
  },
  30_000,
);

live(
  () => api().listRoutes({ asset: "btc" }),
  (reading) => {
    fill(
      byId("limits"),
      unavailable(reading, "Limits and fees are"),
      (reading.value ?? []).map((r) => {
        const unit = r.direction === "deposit" ? "BTC" : "tkBTC";
        return [
          h(
            "h2",
            { class: "mt" },
            r.direction === "deposit"
              ? "Bitcoin to Stellar"
              : "Stellar to Bitcoin",
          ),
          rows([
            ["State", r.status === "open" ? "Open" : "Closed right now"],
            ["Smallest", `${fixed(r.minimum)} ${unit}`],
            ["Largest", `${fixed(r.maximum)} ${unit}`],
            ...(r.status === "open"
              ? ([["Left right now", `${fixed(r.available)} ${unit}`]] as [
                  string,
                  string,
                ][])
              : []),
            [
              "Fee",
              `${percent(r.fee.basis_points)}, at least ${fixed(r.fee.minimum)} ${r.direction === "deposit" ? "tkBTC" : "BTC"}`,
            ],
          ]),
        ];
      }),
    );
  },
  30_000,
);
