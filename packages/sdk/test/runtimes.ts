// Bundles the cases and runs them in Node and in a real browser, from another origin than
// the API. Without a browser on this machine the browser bundle is only built.
import { fileURLToPath } from "node:url";

import { start } from "./mock.ts";

const entry = fileURLToPath(new URL("./cases.ts", import.meta.url));
const bundle = async (target: "node" | "browser") => {
  const built = await Bun.build({ entrypoints: [entry], target });
  return built.outputs[0]!.text();
};

const api = await start();
let failed = 0;
const report = (where: string, result: { failed: number; lines: string[] }) => {
  if (result.failed) console.log(result.lines.join("\n"));
  console.log(
    `${where}: ${result.lines.length - result.failed} passed, ${result.failed} failed`,
  );
  failed += result.failed;
};

const main = `\nrunCases(process.argv[2]).then((r) => console.log(JSON.stringify(r)));`;
const file = `${process.env["TMPDIR"] ?? "/tmp"}/toketoke-cases-${process.pid}.mjs`;
await Bun.write(file, (await bundle("node")) + main);
const node = Bun.spawn(["node", file, api.url], { stderr: "inherit" });
const said = await new Response(node.stdout).text();
report("node", JSON.parse(said) as Parameters<typeof report>[1]);
await Bun.file(file).delete();

const script = await bundle("browser");
const site = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) =>
    new URL(request.url).pathname === "/cases.js"
      ? new Response(`${script}\nglobalThis.runCases = runCases;`, {
          headers: { "content-type": "text/javascript" },
        })
      : new Response(
          "<!doctype html><title>cases</title><script type=module src=/cases.js></script>",
          {
            headers: { "content-type": "text/html" },
          },
        ),
});
const { chromium } = await import("playwright-core");
const browser = await chromium
  .launch()
  .catch(() => chromium.launch({ channel: "chrome" }).catch(() => null));
if (browser) {
  const page = await browser.newPage();
  await page.goto(site.url.href);
  await page.waitForFunction(() => "runCases" in globalThis);
  const run = (url: string) =>
    (
      globalThis as unknown as {
        runCases: (u: string) => Promise<{ failed: number; lines: string[] }>;
      }
    ).runCases(url);
  report(`chromium ${browser.version()}`, await page.evaluate(run, api.url));
  await browser.close();
} else {
  console.log(
    `browser: no browser here, bundle built (${script.length} bytes)`,
  );
}
api.stop();
await site.stop(true);
process.exit(failed ? 1 : 0);
