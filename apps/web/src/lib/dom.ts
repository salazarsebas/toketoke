// Everything that shows data goes through here. No markup is ever parsed from a
// string, so nothing the API says can become an element.
import { allowed } from "./links.ts";

export type Child = Node | string | number | false | null | undefined | Child[];
type Attrs = Record<
  string,
  string | number | boolean | null | undefined | ((event: Event) => void)
>;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Attrs = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (value === null || value === undefined || value === false) continue;
    if (typeof value === "function")
      element.addEventListener(name.slice(2), value);
    else element.setAttribute(name, value === true ? "" : String(value));
  }
  append(element, children);
  return element;
}

/** An event handler that waits for things. It handles its own errors. */
export const task =
  <A extends unknown[]>(run: (...args: A) => Promise<void>) =>
  (...args: A): void =>
    void run(...args);

export function append(parent: Element, children: Child[]): void {
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    if (Array.isArray(child)) append(parent, child);
    else parent.append(child instanceof Node ? child : String(child));
  }
}

export function fill(target: Element, ...children: Child[]): void {
  target.replaceChildren();
  append(target, children);
}

export const byId = <T extends HTMLElement = HTMLElement>(id: string): T => {
  const element = document.getElementById(id);
  if (!element) throw new Error(`no element #${id}`);
  return element as T;
};

const PATHS = {
  check: "M4 10.5l4 4 8-9",
  alert: "M10 3.2L17.8 16.8H2.2zM10 8.2v4M10 14.4v.2",
  stop: "M7 2.8h6L17.2 7v6L13 17.2H7L2.8 13V7zM7.6 7.6l4.8 4.8M12.4 7.6l-4.8 4.8",
  info: "M10 2.8a7.2 7.2 0 1 1 0 14.4a7.2 7.2 0 1 1 0-14.4M10 9.4v4.4M10 6.3v.2",
  clock: "M10 2.8a7.2 7.2 0 1 1 0 14.4a7.2 7.2 0 1 1 0-14.4M10 6v4.2l2.8 1.8",
  copy: "M7 7h9v9H7zM4 12.5V4h8.5",
  download: "M10 3v9M6 8.5l4 4 4-4M4 16.5h12",
};

export function icon(name: keyof typeof PATHS): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("class", "i");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", PATHS[name]);
  svg.append(path);
  return svg;
}

export type Tone = "" | "warn" | "bad";

export const note = (
  tone: Tone,
  name: keyof typeof PATHS,
  ...children: Child[]
) => h("div", { class: `note ${tone}` }, icon(name), children);

export const rows = (list: [Child, Child, "sum"?][], cls = "") =>
  h(
    "dl",
    { class: `rows ${cls}` },
    list.map(([key, value, sum]) => [
      h("dt", { class: sum }, key),
      h("dd", { class: sum }, value),
    ]),
  );

/** An amount at full size. Hollow until it is final on its network. */
export function amount(
  value: string,
  unit: string,
  hollow = false,
): HTMLElement {
  const element = h(
    "p",
    { class: "amt shown" },
    h("span", { class: hollow ? "hollow" : null }, value),
    h("span", { class: "unit" }, unit),
  );
  element.style.setProperty("--chars", String(Math.max(10, value.length)));
  return element;
}

export const copyButton = (value: string, label: string) =>
  h(
    "button",
    { type: "button", class: "copy small", "data-copy": value },
    icon("copy"),
    h("span", {}, label),
  );

export const link = (href: string | null | undefined, ...children: Child[]) =>
  href && allowed(href)
    ? h(
        "a",
        { href, ...(href.startsWith("/") ? {} : { rel: "noreferrer" }) },
        children,
      )
    : h("span", {}, children);

export const walletLink = () =>
  h(
    "a",
    { href: "https://varialwallet.com/", rel: "noreferrer" },
    "Get Varial",
  );

export const walletHelp = () =>
  h(
    "p",
    { class: "hint soft" },
    "Signing needs the Varial wallet, formerly Freighter (",
    walletLink(),
    "). To switch it to testnet, open it, click your account at the top, then Settings and Network, and pick Test Net.",
  );

export function download(name: string, text: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  h("a", { href: url, download: name }).click();
  // A browser that asks first reads the file long after the click.
  addEventListener("pagehide", () => URL.revokeObjectURL(url), { once: true });
}

export function say(text: string): void {
  const region = document.getElementById("said");
  if (!region) return;
  region.textContent = "";
  requestAnimationFrame(() => (region.textContent = text));
}
