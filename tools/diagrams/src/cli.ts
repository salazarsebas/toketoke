// `draw` writes docs/diagrams, `check` fails if it differs from the sources.
import { resolve } from "node:path";

import { attestationMessage } from "./diagrams/attestation-message.ts";
import { attestationReuse } from "./diagrams/attestation-reuse.ts";
import { bitcoinIn } from "./diagrams/bitcoin-in.ts";
import { bitcoinOut } from "./diagrams/bitcoin-out.ts";
import { bitcoinPayout } from "./diagrams/bitcoin-payout.ts";
import { bitcoinProof } from "./diagrams/bitcoin-proof.ts";
import { bitcoinScripts } from "./diagrams/bitcoin-scripts.ts";
import { chainsParts } from "./diagrams/chains-parts.ts";
import { chainsSendOnce } from "./diagrams/chains-send-once.ts";
import { contractsCalls } from "./diagrams/contracts-calls.ts";
import { cratesMap } from "./diagrams/crates-map.ts";
import { depositAddress } from "./diagrams/deposit-address.ts";
import { guardianChecks } from "./diagrams/guardian-checks.ts";
import { intoStellar } from "./diagrams/into-stellar.ts";
import { outOfStellar } from "./diagrams/out-of-stellar.ts";
import { overview } from "./diagrams/overview.ts";
import { serverParts } from "./diagrams/server-parts.ts";
import { solanaAccounts } from "./diagrams/solana-accounts.ts";
import { transferStates } from "./diagrams/transfer-states.ts";
import { vaultRelease } from "./diagrams/vault-release.ts";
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
  // Those of the parts.
  cratesMap,
  bitcoinProof,
  bitcoinPayout,
  attestationMessage,
  attestationReuse,
  chainsParts,
  chainsSendOnce,
  guardianChecks,
  serverParts,
  contractsCalls,
  vaultRelease,
  solanaAccounts,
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
