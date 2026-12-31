import { resolve } from "node:path";

import * as fontkit from "fontkit";
import subsetFont from "subset-font";

const DIR = resolve(import.meta.dir, "../../../apps/web/public/fonts");
const FILES = { gothic: "special-gothic", mono: "atkinson-mono" };

export type Family = keyof typeof FILES;
export type Weight = 400 | 600 | 700;

const source = async (family: Family) =>
  Buffer.from(await Bun.file(`${DIR}/${FILES[family]}.woff2`).arrayBuffer());

// Every printable ASCII character, which is all that the diagrams may use.
const ASCII = Array.from({ length: 95 }, (_, i) =>
  String.fromCharCode(32 + i),
).join("");

/** The font with its weight pinned, so that widths are those the browser draws. */
async function instance(family: Family, weight: Weight) {
  const sfnt = await subsetFont(await source(family), ASCII, {
    targetFormat: "sfnt",
    variationAxes: { wght: weight },
  });
  return fontkit.create(sfnt) as fontkit.Font;
}

const WEIGHTS: Weight[] = [400, 600, 700];
const loaded = new Map<string, fontkit.Font>();
for (const family of Object.keys(FILES) as Family[])
  for (const weight of WEIGHTS)
    loaded.set(`${family} ${weight}`, await instance(family, weight));

export function measure(
  text: string,
  family: Family,
  size: number,
  weight: Weight,
  spacing = 0,
): number {
  const font = loaded.get(`${family} ${weight}`)!;
  if ([...text].some((c) => c < " " || c > "~"))
    throw new Error(`not plain ASCII: ${text}`);
  return (
    (font.layout(text).advanceWidth / font.unitsPerEm) * size +
    spacing * text.length
  );
}

/** A woff2 with only these characters, as a data URI. */
export async function embed(
  family: Family,
  chars: Set<string>,
): Promise<string> {
  const woff2 = await subsetFont(
    await source(family),
    [...chars].sort().join(""),
    { targetFormat: "woff2" },
  );
  return `data:font/woff2;base64,${woff2.toString("base64")}`;
}
