// `draw` writes docs/diagrams, `check` fails if it differs from the sources.
import { resolve } from "node:path";

import { bitcoinIn } from "./diagrams/bitcoin-in.ts";
import { bitcoinOut } from "./diagrams/bitcoin-out.ts";
import { bitcoinScripts } from "./diagrams/bitcoin-scripts.ts";
import { depositAddress } from "./diagrams/deposit-address.ts";
import { intoStellar } from "./diagrams/into-stellar.ts";
import { outOfStellar } from "./diagrams/out-of-stellar.ts";
import { overview } from "./diagrams/overview.ts";
import { transferStates } from "./diagrams/transfer-states.ts";
import { whoCanDoWhat } from "./diagrams/who-can-do-what.ts";
import { Canvas, type Diagram, type Theme } from "./draw.ts";

const DIAGRAMS: Diagram[] = [
  overview,
  intoStellar,
  depositAddress,
  outOfStellar,
  bitcoinIn,
  bitcoinOut,
  bitcoinScripts,
  whoCanDoWhat,
  transferStates,
];
const OUT = resolve(import.meta.dir, "../../../docs/diagrams");

const files = new Map<string, string>();
for (const d of DIAGRAMS)
  for (const theme of ["light", "dark"] as Theme[]) {
    const canvas = new Canvas(theme);
    const height = d.draw(canvas);
    const name = theme === "dark" ? `${d.name}-dark.svg` : `${d.name}.svg`;
    files.set(name, await canvas.svg(height, d.title, d.desc));
  }

const command = process.argv[2];
if (command === "draw") {
  for (const [name, svg] of files) await Bun.write(`${OUT}/${name}`, svg);
} else if (command === "check") {
  const found = [...new Bun.Glob("*.svg").scanSync(OUT)];
  const wrong = [...new Set([...found, ...files.keys()])].filter(
    (name) => !files.has(name) || !found.includes(name),
  );
  for (const [name, svg] of files)
    if (
      found.includes(name) &&
      (await Bun.file(`${OUT}/${name}`).text()) !== svg
    )
      wrong.push(name);
  if (wrong.length) {
    console.error(`not what the source draws: ${wrong.sort().join(", ")}`);
    process.exit(1);
  }
} else {
  console.error("usage: cli.ts draw|check");
  process.exit(1);
}
