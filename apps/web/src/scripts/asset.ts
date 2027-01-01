import { api } from "../lib/api.ts";
import { byId, copyButton, fill, h, link, note, rows } from "../lib/dom.ts";
import { percent, when } from "../lib/format.ts";
import { live, unavailable } from "../lib/live.ts";
import { coins, net } from "../lib/networks.ts";
import { disagrees, disagreesText, pinned } from "../lib/token.ts";
import { explorer } from "../lib/views.ts";

const address = (value: string) => [
  h("span", { class: "mono break" }, value),
  h("br"),
  copyButton(value, "Copy"),
];

const n = net(
  document.querySelector<HTMLElement>("[data-token]")!.dataset.token!,
)!;
const t = pinned(n.id);

live(
  async () => {
    const [assets, reserves] = await Promise.all([
      api().listAssets(),
      api()
        .listReserves()
        .catch(() => null),
    ]);
    return {
      assets,
      reserve: reserves?.find((r) => r.asset === n.id) ?? null,
    };
  },
  (reading) => {
    const { value } = reading;
    fill(
      byId("token"),
      unavailable(reading, "The supply is"),
      t
        ? [
            value && disagrees(value.assets, t.reference, t.contract, n.id)
              ? note("bad", "stop", h("p", {}, disagreesText(n.token)))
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
                  ? `${coins(value.reserve.issued.amount)} ${t.code}`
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
            h("h3", { class: "mt" }, "To hold it"),
            h(
              "p",
              { class: "prose" },
              "An account on Stellar has to accept a token before it can receive it. This is called a trustline. Add it in your wallet with the code and issuer above. Stellar locks 0.5 XLM while you hold it.",
            ),
          ]
        : h("p", { class: "soft" }, "This site lists no token."),
    );
  },
  30_000,
);

live(
  () => api().listRoutes({ asset: n.id }),
  (reading) => {
    fill(
      byId("limits"),
      unavailable(reading, "Limits and fees are"),
      (reading.value ?? [])
        .filter((r) => r.asset === n.id)
        .map((r) => {
          const unit = r.direction === "deposit" ? n.symbol : n.token;
          return [
            h(
              "h2",
              { class: r.direction === "deposit" ? "" : "mt" },
              r.direction === "deposit"
                ? `${n.chainName} to Stellar`
                : `Stellar to ${n.chainName}`,
            ),
            rows([
              ["State", r.status === "open" ? "Open" : "Closed right now"],
              ["Smallest", `${coins(r.minimum)} ${unit}`],
              ["Largest", `${coins(r.maximum)} ${unit}`],
              ...(r.status === "open"
                ? ([["Left right now", `${coins(r.available)} ${unit}`]] as [
                    string,
                    string,
                  ][])
                : []),
              [
                "Fee",
                `${percent(r.fee.basis_points)}, at least ${coins(r.fee.minimum)} ${r.direction === "deposit" ? n.token : n.symbol}`,
              ],
              ...(r.fee.next
                ? ([
                    [
                      `Fee from ${when(r.fee.next.from)}`,
                      `at least ${coins(r.fee.next.minimum)} ${r.direction === "deposit" ? n.token : n.symbol}`,
                    ],
                  ] as [string, string][])
                : []),
            ]),
          ];
        }),
    );
  },
  30_000,
);
