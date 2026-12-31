// `write`, `part` and `vsize` of `crates/bitcoin/src/payout.rs`.
import type { Diagram, Point } from "../draw.ts";

const PARTS: [string, string][] = [
  ["version 3", "nobody can pin it (BIP 431)"],
  ["inputs", "one per coin, not signed yet"],
  ["outputs to payees", "in the order given"],
  ["outputs to the vault", "what is left, split evenly"],
  ["anchor", "0 satoshis, open to anybody"],
  ["lock time", "none"],
];
const ROW = (i: number) => 64 + i * 62;

const GIVEN = [
  { tag: "36 BYTES EACH", title: "Coins", mono: ["which to spend"], to: 1 },
  { tag: "VALUE, SCRIPT", title: "Payees", mono: ["whom to pay"], to: 2 },
  { tag: "VALUE, PARTS", title: "Rest", mono: ["back to the vault"], to: 3 },
];

export const bitcoinPayout: Diagram = {
  name: "bitcoin-payout",
  title: "How a payout is written",
  desc: "Given are the coins to spend, the payees with their amounts, and what goes back to the vault. The transaction is written from them byte by byte: version 3, one input per coin without a signature, the outputs to the payees, the outputs to the vault, an anchor of 0 satoshis that anybody can spend, and no lock time. Its id does not depend on signatures, so it is known before anybody signs. Its size with the signatures is computed too. The transaction pays no fee, a child that spends the anchor pays for both.",
  draw(c) {
    c.frame(24, 36, 230, 420, "GIVEN");
    c.frame(330, 36, 340, 420, "THE TRANSACTION", "bitcoin");
    PARTS.forEach(([title, sub], i) =>
      c.cell(346, ROW(i), 308, 56, { kind: "row", title, sub }),
    );
    GIVEN.forEach(({ to, ...box }, i) => {
      const y = 68 + i * 128;
      c.box({ x: 40, y, w: 198, h: 96, ...box });
      const [from, end] = [y + 48, ROW(to) + 28];
      const way: Point[] =
        from === end
          ? [
              [238, from],
              [346, end],
            ]
          : [
              [238, from],
              [292, from],
              [292, end],
              [346, end],
            ];
      c.arrow(way);
    });
    c.box({
      x: 740,
      y: 76,
      w: 236,
      h: 128,
      tone: "accent",
      tag: "SHA-256 TWICE",
      title: "Transaction id",
      mono: ["known before", "anybody signs"],
    });
    c.box({
      x: 740,
      y: 288,
      w: 236,
      h: 128,
      tag: "VIRTUAL BYTES",
      title: "Size when signed",
      mono: ["so that the child", "can pay enough"],
    });
    for (const y of [140, 352])
      c.arrow([
        [670, y],
        [740, y],
      ]);
    c.sentence(496, [
      "The same coins and payees always give the same bytes, so every signer writes the transaction itself.",
      "It pays no fee. A child that spends the anchor pays for both.",
    ]);
    c.legend(550, [
      { swatch: "accent", text: "What signers compare" },
      { swatch: "plain", text: "Given, or computed" },
      { swatch: "quiet", text: "Part of the transaction" },
    ]);
    return 606;
  },
};
