// The way back of a deposit to a vault: while the coins wait at the deposit address, the
// refund address can take them, alone. What that needs is computed in this browser and kept
// here, so that it does not depend on the server.
import type { RefundCall } from "toketoke";

import {
  type Child,
  copyButton,
  download,
  fill,
  h,
  link,
  note,
} from "./dom.ts";
import { explorerUrl, type Net } from "./networks.ts";

export interface WayBack {
  /** The refund address, as the person wrote it. */
  address: string;
  /** Hex. Says which deposit it is. */
  inner: string;
  /** The deposit address. */
  deposit: string;
  call: RefundCall;
}

/** As `examples/take-back-vault.ts` reads it. No secret is in it. */
export const wayBackFile = (asset: string, w: WayBack): string =>
  `${JSON.stringify({ asset, address: w.address, inner: w.inner, deposit: w.deposit }, null, 2)}\n`;

export function saveWayButton(asset: string, w: WayBack): HTMLElement {
  const button = h(
    "button",
    { type: "button", class: "btn slim line mt-s" },
    "Save the way back",
  );
  button.addEventListener("click", () =>
    download(`toketoke-way-back-${asset}.json`, wayBackFile(asset, w)),
  );
  return button;
}

const value = (text: string, label: string): Child => [
  h("span", { class: "mono break" }, text),
  " ",
  copyButton(text, label),
];

/** The fields of the transaction, as a wallet or a script of the network wants them. */
function fields(w: WayBack): [string, Child][] {
  const { call } = w;
  const from: [string, Child] = [
    "From your refund address",
    value(w.address, "Copy refund address"),
  ];
  if ("to" in call)
    return [
      from,
      ["To (the vault)", value(call.to, "Copy vault address")],
      ["Amount", h("span", { class: "mono" }, "0")],
      ["Data", value(call.data, "Copy data")],
    ];
  if ("contractAddress" in call)
    return [
      from,
      ["Contract (the vault)", value(call.contractAddress, "Copy contract")],
      ["Function", h("span", { class: "mono" }, call.entrypoint)],
      ["Call data", value(call.calldata.join(", "), "Copy call data")],
    ];
  return [
    from,
    ["Program", value(call.programId, "Copy program")],
    ["Instruction data, base64", value(call.data, "Copy data")],
    ...call.keys.map((k, i): [string, Child] => [
      `Account ${i + 1}${k.isSigner ? ", signer" : ""}${k.isWritable ? ", writable" : ""}`,
      value(k.pubkey, `Copy account ${i + 1}`),
    ]),
  ];
}

interface Provider {
  request(args: { method: string; params?: unknown[] }): Promise<unknown>;
}

/** An Ethereum wallet that put itself into the page. */
const injected = (): Provider | undefined =>
  (window as unknown as { ethereum?: Provider }).ethereum;

/**
 * Has the wallet of the browser send the call, which it shows before it signs. Only from the
 * refund address and on the vault's network: anywhere else the vault refuses it or the
 * network is another, and the fee is lost.
 */
async function sendInjected(
  wallet: Provider,
  n: Net,
  w: WayBack & { call: { to: string; data: string } },
): Promise<string> {
  const [account] = (await wallet.request({
    method: "eth_requestAccounts",
  })) as string[];
  if (account?.toLowerCase() !== w.address.toLowerCase())
    throw new Error(
      "Your wallet is on another account. Switch it to the refund address and try again.",
    );
  const chain = (await wallet.request({ method: "eth_chainId" })) as string;
  if (BigInt(chain) !== BigInt(n.chain.split(":")[1]!))
    throw new Error(
      `Your wallet is on another network. Switch it to ${n.chainName} and try again.`,
    );
  const hash = await wallet.request({
    method: "eth_sendTransaction",
    params: [{ from: account, to: w.call.to, data: w.call.data }],
  });
  if (typeof hash !== "string" || !/^0x[0-9a-f]{64}$/i.test(hash))
    throw new Error("Your wallet did not say which transaction it sent.");
  return hash;
}

/** What was sent from this page, by deposit address, so that a redraw keeps saying it. */
const sent = new Map<string, string>();
/** Whether the person had it open, which a redraw of the page must not undo. */
let open: boolean | null = null;

export function takeBack(
  n: Net,
  w: WayBack,
  {
    expanded,
    withSave,
    whileBusy,
  }: {
    /** Open when the transfer is stuck. */
    expanded: boolean;
    /** False where the page offers the file already. */
    withSave: boolean;
    whileBusy: (run: () => Promise<void>) => Promise<void>;
  },
): HTMLElement {
  const { symbol, chainName: network, route } = n;
  const result = h("div", { role: "status" });
  const showSent = (hash: string) =>
    fill(
      result,
      note(
        "",
        "clock",
        h(
          "p",
          {},
          `Your wallet sent it. Once ${network} has it, the ${symbol} is back at your refund address. `,
          link(explorerUrl(n, "tx", hash.toLowerCase()), "See the transaction"),
          ".",
        ),
      ),
    );
  const before = sent.get(w.deposit);
  if (before) showSent(before);

  const wallet = route?.kind === "ethereum" ? injected() : undefined;
  let button: HTMLButtonElement | null = null;
  if (wallet && "to" in w.call) {
    const call = w.call;
    button = h(
      "button",
      { type: "button", class: "btn slim line mt-s" },
      "Send it with my browser wallet",
    );
    button.addEventListener("click", () => {
      void whileBusy(async () => {
        button!.disabled = true;
        try {
          const hash = await sendInjected(wallet, n, { ...w, call });
          sent.set(w.deposit, hash);
          showSent(hash);
        } catch (error) {
          // A wallet's refusal is often no Error, and its words are not ours to show.
          fill(
            result,
            note(
              "bad",
              "stop",
              h(
                "p",
                {},
                error instanceof Error
                  ? error.message
                  : "Your wallet did not send it. Nothing moved.",
              ),
            ),
          );
        } finally {
          button!.disabled = false;
        }
      });
    });
  }

  const box = h(
    "details",
    { class: "mt take-back", open: open ?? expanded },
    h("summary", {}, `Take your ${symbol} back`),
    h(
      "p",
      { class: "small mt-s" },
      `While the coins wait at the deposit address, your refund address can take all of them back. Nobody has to agree, toketoke included. It stops working once they have been moved into the vault.`,
    ),
    h(
      "p",
      { class: "small mt-s" },
      `Send this transaction on ${network}. The refund address pays the network fee.`,
    ),
    h(
      "dl",
      { class: "rows mt-s" },
      fields(w).map(([key, content]) => [
        h("dt", {}, key),
        h("dd", {}, content),
      ]),
    ),
    button,
    result,
    h(
      "p",
      { class: "small soft mt-s" },
      route?.kind === "solana"
        ? "Solana wallets cannot send this by hand. The script take-back-vault.ts in our repository does, with the saved file and the key of the refund address."
        : "If your wallet cannot send this by hand, the script take-back-vault.ts in our repository does, with the saved file and the key of the refund address.",
    ),
    withSave && saveWayButton(n.id, w),
  );
  box.addEventListener("toggle", () => (open = box.open));
  return box;
}
