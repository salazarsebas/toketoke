// The two witness scripts of `crates/bitcoin/src/script.rs`.
import type { Canvas, Diagram } from "../draw.ts";

interface Way {
  tag: string;
  title: string;
  mono: string[];
  then: string;
  note: string;
}

function address(
  c: Canvas,
  y: number,
  label: string,
  title: string,
  holds: string,
  ways: [Way, Way],
) {
  c.frame(24, y, 952, 288, label, "bitcoin");
  const middle = y + 152;
  c.box({
    x: 40,
    y: middle - 52,
    w: 200,
    h: 104,
    tone: "accent",
    tag: "P2WSH",
    title,
    mono: [holds],
  });
  ways.forEach((way, i) => {
    const top = y + 32 + i * 128;
    c.box({ x: 330, y: top, w: 300, h: 112, ...way });
    c.box({
      x: 720,
      y: top,
      w: 240,
      h: 112,
      tag: "THEN",
      title: way.then,
      mono: [way.note],
    });
    const leave = middle + (i ? 14 : -14);
    c.arrow([
      [240, leave],
      [285, leave],
      [285, top + 56],
      [330, top + 56],
    ]);
    c.arrow([
      [630, top + 56],
      [720, top + 56],
    ]);
  });
}

const both = (note: string, then: string): Way => ({
  tag: "PATH 1",
  title: "Both groups",
  mono: ["5 of 7 and 2 of 3", "at any time"],
  then,
  note,
});

export const bitcoinScripts: Diagram = {
  name: "bitcoin-scripts",
  title: "Who can spend a coin on Bitcoin",
  desc: "A coin at the vault address can be spent by 5 of 7 operators together with 2 of 3 co-signers at any time, or by 2 of 3 recovery holders once it has not moved for 26,280 blocks, about six months. A coin at a deposit address can be spent by the same two groups at any time, or by your own refund key alone once it is 4,320 blocks old, about 30 days.",
  draw(c) {
    address(c, 36, "VAULT ADDRESS", "Vault", "the reserve", [
      both("recorded on Stellar", "Payout or move"),
      {
        tag: "PATH 2",
        title: "Recovery holders",
        mono: ["2 of 3, after 26,280", "blocks without a move"],
        then: "Recovery",
        note: "about six months",
      },
    ]);
    address(c, 352, "DEPOSIT ADDRESS", "Your deposit", "one per transfer", [
      both("or a refund to you", "Into the vault"),
      {
        tag: "PATH 2",
        title: "Your key alone",
        mono: ["after 4,320 blocks,", "about 30 days"],
        then: "Back to you",
        note: "nobody else signs",
      },
    ]);
    c.sentence(682, [
      "No single key can spend a coin, except yours on your own old deposit.",
    ]);
    c.legend(712, [
      { swatch: "accent", text: "Bitcoin held by a script" },
      { swatch: "plain", text: "A way to spend it, and what follows" },
    ]);
    return 768;
  },
};
