// `release` of the vaults in `vaults/ethereum`, `vaults/solana` and
// `vaults/starknet`. The limits are those of `tools/deploy`.
import type { Diagram } from "../draw.ts";

const CHECKS: [string, string][] = [
  ["Operators signed", "5 of the 7 of the current set"],
  ["Co-signers signed", "2 of the 3 of the current set"],
  ["For this vault and set", "the message names both"],
  ["This id was never paid", "each withdrawal counts once"],
  ["Enough may leave now", "a burst, then so much a day"],
];

const LIMITS = [
  ["ethereum", "Ethereum", ["1 ETH at once", "10 ETH a day"]],
  ["solana", "Solana", ["50 SOL at once", "500 SOL a day"]],
  ["starknet", "Starknet", ["100,000 STRK at once", "1,000,000 STRK a day"]],
] as const;

export const vaultRelease: Diagram = {
  name: "vault-release",
  title: "What a vault checks before it pays",
  desc: "Anybody may call release with the signatures of a withdrawal. The vault pays only if 5 of 7 operators and 2 of 3 co-signers signed, the message names this vault on this network and its current set of guardians, this id was never paid, and enough may leave now. At once at most 1 ETH, 50 SOL or 100,000 STRK leave, and ten times that a day. There is no owner, no pause and no upgrade.",
  draw(c) {
    c.box({
      x: 24,
      y: 158,
      w: 200,
      h: 124,
      tone: "quiet",
      tag: "ANYBODY",
      title: "Calls release",
      mono: ["with the signatures", "of both groups"],
    });
    c.frame(296, 36, 350, 368, "THE VAULT CHECKS");
    CHECKS.forEach(([title, sub], i) =>
      c.cell(312, 62 + i * 66, 318, 58, { kind: "row", title, sub }),
    );
    c.arrow([
      [224, 220],
      [296, 220],
    ]);
    c.box({
      x: 726,
      y: 62,
      w: 250,
      h: 104,
      tone: "accent",
      tag: "ALL OF THEM",
      title: "Pays the address",
      mono: ["named on Stellar"],
    });
    c.box({
      x: 726,
      y: 274,
      w: 250,
      h: 104,
      tag: "ONE IS MISSING",
      title: "Nothing happens",
      mono: ["the coins stay"],
    });
    c.arrow(
      [
        [646, 114],
        [726, 114],
      ],
      { accent: true },
    );
    c.arrow([
      [646, 326],
      [726, 326],
    ]);
    LIMITS.forEach(([mark, title, limit], i) => {
      const x = 24 + i * 322;
      c.box({ x, y: 444, w: 308, h: 96, title, mono: [...limit] });
      c.mark(mark, x + 16, 460, 20);
    });
    c.sentence(580, [
      "A vault has no owner, no pause and no upgrade. The two groups together can name the next ones.",
    ]);
    c.legend(610, [
      { swatch: "accent", text: "Coins leave" },
      { swatch: "plain", text: "Coins stay, and the limits" },
      { swatch: "quiet", text: "Outside" },
    ]);
    return 666;
  },
};
