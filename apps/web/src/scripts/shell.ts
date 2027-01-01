// What every page does: theme, copy buttons, the status line and the wallet button.
import { api } from "../lib/api.ts";
import { byId, fill, h, note, say, task, walletLink } from "../lib/dom.ts";
import { clock, short } from "../lib/format.ts";
import { live } from "../lib/live.ts";
import { connectWallet, walletAddress } from "../lib/wallet.ts";

byId("theme").addEventListener("click", () => {
  const root = document.documentElement;
  const dark = root.dataset.theme
    ? root.dataset.theme === "dark"
    : matchMedia("(prefers-color-scheme: dark)").matches;
  const theme = dark ? "light" : "dark";
  root.dataset.theme = theme;
  try {
    localStorage.setItem("theme", theme);
  } catch {
    // Storage is blocked: the choice is just not kept.
  }
});
for (const a of document.querySelectorAll<HTMLAnchorElement>("[data-bar]"))
  if (a.dataset.bar === location.pathname && !location.search)
    a.setAttribute("aria-current", "page");

document.addEventListener(
  "click",
  task(async (event) => {
    const button = (event.target as Element).closest<HTMLButtonElement>(
      "[data-copy]",
    );
    if (!button) return;
    const label = button.querySelector("span");
    try {
      await navigator.clipboard.writeText(button.dataset.copy ?? "");
    } catch {
      return say("Copy failed. Select the text instead.");
    }
    say("Copied");
    if (!label) return;
    const was = label.textContent;
    label.textContent = "Copied";
    setTimeout(() => (label.textContent = was), 1600);
  }),
);

const connect = byId<HTMLButtonElement>("connect");
function showWallet(): void {
  const address = walletAddress();
  if (address) fill(connect, short(address, 4));
  else
    fill(connect, "Connect", h("span", { class: "more-of" }, "\u00a0wallet"));
  // Its name has to hold the words on it, so those are the name until there is an address.
  if (address)
    connect.setAttribute(
      "aria-label",
      `${short(address, 4)}, connected wallet ${address}. Connect again`,
    );
  else connect.removeAttribute("aria-label");
}
showWallet();
window.addEventListener("wallet", showWallet);
connect.addEventListener("click", () => {
  const slot = byId("wallet-problem");
  fill(slot);
  connectWallet().catch((error: unknown) => {
    const text =
      error instanceof Error ? error.message : "The wallet did not connect.";
    fill(
      slot,
      h(
        "div",
        { class: "wide" },
        note("bad", "stop", h("p", {}, text), h("p", {}, walletLink())),
      ),
    );
  });
});

const thruput = document.querySelectorAll<HTMLElement>(
  'nav a[href="/thruput/"]',
);
if (thruput.length)
  void fetch("/v1/thruput")
    .then((r) => r.status !== 404)
    // Not reachable is not the same as not served.
    .catch(() => true)
    .then((served) => {
      for (const a of thruput) a.hidden = !served;
    });

const status = byId("head-status");
live(
  () => api().getStatus(),
  ({ value, failingSince }) => {
    if (failingSince || !value) {
      status.textContent = failingSince
        ? `Status unknown since ${clock(failingSince)}`
        : "Status";
      return;
    }
    const open = value.directions.filter((d) => d.status === "open").length;
    status.textContent =
      value.status === "down"
        ? "Not working right now"
        : open === value.directions.length && open
          ? value.status === "degraded"
            ? "Open both ways, with delays"
            : "Open both ways"
          : open
            ? "One direction is closed"
            : "Closed both ways";
  },
  30_000,
);
