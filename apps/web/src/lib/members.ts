import type { NetworkStatus, readVault } from "toketoke";

import { type Child, copyButton, h, link } from "./dom.ts";
import { ago, short, when } from "./format.ts";
import { signedUrl } from "./links.ts";
import { explorer, table } from "./views.ts";

type Member = NetworkStatus["guardians"]["members"][number];

/** A name is a short label. Anything longer could be a message in disguise. */
export const signerName = (m: Member): Child =>
  m.name && /^[\w .-]{1,30}$/.test(m.name)
    ? m.name
    : h("span", { class: "mono" }, short(m.account, 6));

type VaultKeys = Pick<
  Awaited<ReturnType<typeof readVault>>,
  "operators" | "cosigners"
>;

/** Whether the keys the server lists are other than the ones in the bridge contract. */
export function keysDiffer(
  guardians: NetworkStatus["guardians"],
  vault: VaultKeys,
): boolean {
  return (
    [
      ["operator", vault.operators.keys],
      ["cosigner", vault.cosigners.keys],
    ] as const
  ).some(([role, keys]) => {
    const listed = guardians.members.flatMap((m) =>
      m.role === role && m.key ? [m.key] : [],
    );
    return listed.sort().join() !== [...keys].sort().join();
  });
}

export function members(guardians: NetworkStatus["guardians"], keys: boolean) {
  return table(
    "Operators and co-signers",
    keys
      ? ["Signer", "Stellar account", "Signing key", "Last signed"]
      : ["Signer", "Stellar account", "Last signed"],
    guardians.members.map((m) => {
      const name = [
        signerName(m),
        " ",
        h(
          "span",
          { class: "soft under" },
          m.role === "operator" ? "operator" : "co-signer",
        ),
      ];
      const account = link(
        explorer.stellar("account", m.account),
        h("span", { class: "mono" }, short(m.account, 6)),
      );
      const last = m.last_signed_at
        ? link(
            signedUrl(m.last_signed_url),
            `${ago(m.last_signed_at)}, ${when(m.last_signed_at)}`,
          )
        : "not yet";
      const key = /^0[23][0-9a-f]{64}$/.test(m.key ?? "")
        ? [
            h("span", { class: "mono break key" }, m.key),
            " ",
            copyButton(m.key!, "Copy"),
          ]
        : "not published";
      return keys ? [name, account, key, last] : [name, account, last];
    }),
  );
}
