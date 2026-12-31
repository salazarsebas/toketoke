// Why a signature over a `Transfer` fits one place only. The fields are those of
// `crates/attestation/src/lib.rs`, the last row is what the contracts add.
import type { Diagram } from "../draw.ts";

const ROWS: [string, string, string, string?][] = [
  [
    "At another contract",
    "destination",
    "The message names one contract on one network",
  ],
  [
    "To pay instead of create",
    "action",
    "Mint and release give different digests",
  ],
  [
    "For another deposit",
    "source",
    "Network, contract, id and index of the event",
  ],
  [
    "For another coin",
    "asset",
    "Network and contract of the coin, hashed together",
  ],
  [
    "For more, or somebody else",
    "amount, recipient",
    "Another number or address is another message",
  ],
  [
    "After the guardians changed",
    "guardian set",
    "It says whose signatures it is waiting for",
  ],
  ["After its time", "expiry", "The contract compares it with its own clock"],
  [
    "A second time",
    "event key",
    "The contract remembers every event it has used",
  ],
];

export const attestationReuse: Diagram = {
  name: "attestation-reuse",
  title: "Why a signature cannot be used for anything else",
  desc: `What somebody could try with a signature, and the field that stops it. ${ROWS.map(([use, field, why]) => `${use}: ${field}. ${why}.`).join(" ")}`,
  draw(c) {
    c.cell(24, 28, 290, 52, { kind: "head", title: "Use it" });
    c.cell(322, 28, 220, 52, { kind: "head", title: "Stopped by" });
    c.cell(550, 28, 426, 52, { kind: "head", title: "Because" });
    ROWS.forEach(([use, field, why], i) => {
      const y = 88 + i * 54;
      c.cell(24, y, 290, 48, { kind: "row", title: use });
      c.cell(322, y, 220, 48, { kind: "main", title: field, sub: undefined });
      c.cell(550, y, 426, 48, { kind: "no", title: why });
    });
    c.sentence(558, [
      "Change one thing and the digest is another one, which nobody signed.",
    ]);
    c.legend(588, [
      { swatch: "accent", text: "Field of the message" },
      { swatch: "quiet", text: "What somebody could try" },
    ]);
    return 644;
  },
};
