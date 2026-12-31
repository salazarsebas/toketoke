// Before every signature: what is being signed, in words and in full.
import { freighterHelp, h, note, rows, say, task } from "./dom.ts";

export function signPanel(options: {
  title: string;
  what: [string, string][];
  /** What the server says will come of it. Shown apart, as it is not signed. */
  reported?: [string, string][];
  button: string;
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
      button.textContent = "Waiting for your wallet and for Stellar…";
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
    { class: "panel confirm", role: "group", "aria-label": options.title },
    h("p", { class: "tag" }, options.title),
    rows(options.what, "plain"),
    options.reported
      ? [
          h(
            "p",
            { class: "cap soft mt-s" },
            "As the server reports it, not part of what you sign",
          ),
          rows(options.reported, "plain"),
        ]
      : null,
    button,
    problem,
    freighterHelp(),
  );
}
