// What every page does: theme, copy buttons, the status line and the wallet button.
import { api } from "../lib/api.ts";
import { byId, fill, freighterLink, h, note, say, task } from "../lib/dom.ts";
import { clock, short } from "../lib/format.ts";
import { live } from "../lib/live.ts";
import { connectWallet, walletAddress } from "../lib/wallet.ts";

const saved = document.documentElement.dataset.theme ?? "";
for (const input of document.querySelectorAll<HTMLInputElement>(
  ".theme input",
)) {
  input.checked = input.value === saved;
  input.addEventListener("change", () => {
    if (input.value) document.documentElement.dataset.theme = input.value;
    else delete document.documentElement.dataset.theme;
    try {
      if (input.value) localStorage.setItem("theme", input.value);
      else localStorage.removeItem("theme");
    } catch {
      // Storage is blocked: the choice is just not kept.
    }
  });
}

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
  connect.textContent = address ? short(address, 4) : "Connect";
  connect.classList.toggle("mono", !!address);
  connect.setAttribute(
    "aria-label",
    address ? `Connected wallet ${address}. Connect again` : "Connect a wallet",
  );
}
showWallet();
window.addEventListener("wallet", showWallet);
connect.addEventListener("click", () => {
  const slot = byId("wallet-problem");
  fill(slot);
  connectWallet().catch((error: unknown) => {
    const text =
      error instanceof Error ? error.message : "Freighter did not connect.";
    fill(
      slot,
      h(
        "div",
        { class: "wide" },
        note("bad", "stop", h("p", {}, text), h("p", {}, freighterLink())),
      ),
    );
  });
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
