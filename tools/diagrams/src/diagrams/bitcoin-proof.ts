// Block 100,000, the example of `crates/bitcoin/README.md`: transaction 1 of
// four, with the two siblings that `merkle` folds and the fields of `header`.
import type { Diagram } from "../draw.ts";

const LEAF = (i: number) => 40 + i * 136;

const FIELDS: [string, string][] = [
  ["version", "4"],
  ["previous block", "32"],
  ["Merkle root", "32"],
  ["time", "4"],
  ["bits, the target", "4"],
  ["nonce", "4"],
];

export const bitcoinProof: Diagram = {
  name: "bitcoin-proof",
  title: "How a payment is shown to be in a Bitcoin block",
  desc: "Block 100,000 has four transactions. To show that transaction 1 is in it, two hashes are enough: the one of transaction 0, and the one of transactions 2 and 3 together. The first is hashed with transaction 1, the result with the second, and that gives the Merkle root. It must equal the root in the block's header of 80 bytes, whose own hash has to be below the target. Transactions 2 and 3 are never needed.",
  draw(c) {
    c.frame(24, 36, 560, 424, "MERKLE BRANCH", "bitcoin");
    c.frame(648, 36, 328, 424, "HEADER, 80 BYTES");

    c.box({
      x: 204,
      y: 64,
      w: 200,
      h: 88,
      tag: "COMPUTED",
      title: "Merkle root",
      mono: ["f3e94742...5766"],
    });
    c.box({
      x: 68,
      y: 200,
      w: 200,
      h: 88,
      tag: "COMPUTED",
      title: "Hash of 0 and 1",
      mono: ["ccdafb73...b815"],
    });
    c.box({
      x: 340,
      y: 200,
      w: 200,
      h: 88,
      tag: "GIVEN",
      title: "Hash of 2 and 3",
      mono: ["8e308990...ae49"],
    });
    c.box({
      x: LEAF(0),
      y: 340,
      w: 120,
      h: 100,
      tag: "GIVEN",
      title: "tx 0",
      mono: ["8c14...6d87"],
    });
    c.box({
      x: LEAF(1),
      y: 340,
      w: 120,
      h: 100,
      tone: "accent",
      tag: "PAYMENT",
      title: "tx 1",
      mono: ["fff2...02c4"],
    });
    for (const i of [2, 3])
      c.box({
        x: LEAF(i),
        y: 340,
        w: 120,
        h: 100,
        tone: "quiet",
        tag: "UNSEEN",
        title: `tx ${i}`,
        mono: ["not needed"],
      });

    const up = (from: number, to: number, bottom: number, top: number) =>
      [
        [from, bottom],
        [from, (bottom + top) / 2],
        [to, (bottom + top) / 2],
        [to, top],
      ] as [number, number][];
    for (const i of [2, 3])
      c.arrow(up(LEAF(i) + 60, 440, 340, 288), { dashed: true });
    c.arrow(up(LEAF(0) + 60, 168, 340, 288));
    c.arrow(up(440, 304, 200, 152));
    c.arrow(up(LEAF(1) + 60, 168, 340, 288), { accent: true });
    c.arrow(up(168, 304, 200, 152), { accent: true });

    FIELDS.forEach(([name, bytes], i) => {
      const y = 62 + i * 42;
      c.cell(664, y, 296, 36, { kind: "row", title: name });
      c.text(946, y + 23, bytes, {
        family: "mono",
        color: "second",
        anchor: "end",
      });
      if (i === 2) c.rect(664.5, y + 0.5, 295, 35, 7, "none", "ink");
    });
    c.arrow(
      [
        [404, 108],
        [616, 108],
        [616, 164],
        [664, 164],
      ],
      { accent: true, label: "MUST BE EQUAL", at: [502, 96] },
    );
    c.arrow([
      [812, 314],
      [812, 344],
    ]);
    c.box({
      x: 664,
      y: 344,
      w: 296,
      h: 100,
      tag: "SHA-256 TWICE",
      title: "Block hash",
      mono: ["000000000003ba27...e506"],
    });
    c.sentence(500, [
      "Two hashes and a header show that a payment is in a block. Its other transactions are never needed.",
      "A header counts because its own hash is below the target, which costs work.",
    ]);
    c.legend(554, [
      { swatch: "accent", text: "The payment" },
      { swatch: "plain", text: "Given with the proof, or computed" },
      { swatch: "quiet", text: "Never seen" },
      { stroke: "accent", text: "The way to the root" },
    ]);
    return 610;
  },
};
