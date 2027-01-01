// Before every signature: what is being signed, in words and in full.
import { h, note, rows, say, task, walletHelp } from "./dom.ts";

export function signPanel(options: {
  title: string;
  what: [string, string][];
  /** What the server says will come of it. Shown apart, as it is not signed. */
  reported?: [string, string][];
  button: string;
  /** For a signature by another wallet than the Stellar one: what to say below the button, and while it waits. */
  other?: { waiting: string; help: string; shown?: [string, string][] };
  /** Called when the person asks to sign. An error is shown and they can try again. */
  sign: () => Promise<void>;
}): HTMLElement {
  const problem = h("div", { role: "alert" });
  const button = h(
    "button",
    { type: "button", class: "btn full" },
    options.button,
  );
  button.addEventListener(
    "click",
    task(async () => {
      button.disabled = true;
      button.textContent =
        options.other?.waiting ?? "Waiting for your wallet and for Stellar…";
      problem.replaceChildren();
      say("Waiting for your wallet");
      try {
        await options.sign();
      } catch (error) {
        problem.append(
          note(
            "bad",
            "stop",
            h(
              "p",
              {},
              error instanceof Error
                ? error.message
                : "It did not work. Nothing moved.",
            ),
          ),
        );
        button.disabled = false;
        button.textContent = options.button;
      }
    }),
  );
  return h(
    "div",
    { class: "sign", role: "group", "aria-label": options.title },
    h("p", { class: "label" }, options.title),
    rows(options.what, "plain"),
    options.reported
      ? [
          h(
            "p",
            { class: "label soft mt-s" },
            "As the server reports it, not part of what you sign",
          ),
          rows(options.reported, "plain"),
        ]
      : null,
    button,
    problem,
    options.other
      ? [
          h("p", { class: "hint soft" }, options.other.help),
          options.other.shown ? rows(options.other.shown, "plain") : null,
        ]
      : walletHelp(),
  );
}
