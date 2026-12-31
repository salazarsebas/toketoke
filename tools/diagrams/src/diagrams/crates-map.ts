// The path dependencies in the Cargo.toml files of this repository.
import type { Diagram } from "../draw.ts";

export const cratesMap: Diagram = {
  name: "crates-map",
  title: "Which part uses which crate",
  desc: "The contracts on Stellar use toketoke-bitcoin. The guardian and the server use toketoke-chains, toketoke-bitcoin and toketoke-attestation, and toketoke-chains uses the other two. The two at the bottom use nothing of ours and are made for crates.io. Guardian and server do not depend on each other.",
  draw(c) {
    c.frame(24, 36, 952, 136, "PROGRAMS AND CONTRACTS");
    c.box({
      x: 40,
      y: 62,
      w: 290,
      h: 92,
      tag: "SOROBAN",
      mark: "stellar",
      title: "Contracts",
      mono: ["bridge and bitcoin-client"],
    });
    c.box({
      x: 402,
      y: 62,
      w: 262,
      h: 92,
      tag: "PROGRAM",
      title: "toketoke-guardian",
      mono: ["checks and signs"],
    });
    c.box({
      x: 698,
      y: 62,
      w: 262,
      h: 92,
      tag: "PROGRAM",
      title: "toketoke-server",
      mono: ["API, relay, worker"],
    });
    c.box({
      x: 402,
      y: 234,
      w: 558,
      h: 92,
      tag: "LIBRARY",
      title: "toketoke-chains",
      mono: ["reads and writes the five networks"],
    });
    c.frame(24, 388, 952, 146, "MADE FOR CRATES.IO");
    c.box({
      x: 40,
      y: 414,
      w: 440,
      h: 102,
      tone: "accent",
      tag: "NO STD, NO ALLOCATION",
      title: "toketoke-bitcoin",
      mono: ["headers, proofs, scripts, payouts"],
    });
    c.box({
      x: 520,
      y: 414,
      w: 440,
      h: 102,
      tone: "accent",
      tag: "EIP-712",
      title: "toketoke-attestation",
      mono: ["the messages that guardians sign"],
    });
    c.arrow([
      [262, 154],
      [262, 414],
    ]);
    for (const x of [533, 829])
      c.arrow([
        [x, 154],
        [x, 234],
      ]);
    c.arrow([
      [440, 326],
      [440, 414],
    ]);
    c.arrow([
      [740, 326],
      [740, 414],
    ]);
    c.sentence(576, [
      "Guardian and server do not depend on each other, so a guardian can be built and read without the server.",
      "Both also use the two crates at the bottom directly.",
    ]);
    c.legend(630, [
      { swatch: "accent", text: "Of use to others" },
      { swatch: "plain", text: "Belongs to this system" },
      { stroke: "solid", text: "Uses" },
    ]);
    return 686;
  },
};
