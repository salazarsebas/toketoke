// `Sender::pass` of `crates/chains/src/stellar/sender.rs` with the verdicts of
// `rules.rs`.
import type { Diagram } from "../draw.ts";

export const chainsSendOnce: Diagram = {
  name: "chains-send-once",
  title: "How a call to Stellar takes effect once",
  desc: "Every pass first looks at the ledger. If the effect is there, the step is done, whoever caused it. If the transaction may still get into a ledger, the same transaction is sent again with a higher fee. Only if it failed or its time is over is a new one built. It is stored before it is sent. Then the next pass looks again.",
  draw(c) {
    c.box({
      x: 24,
      y: 168,
      w: 220,
      h: 124,
      tag: "EVERY PASS",
      mark: "stellar",
      title: "Look at the ledger",
      mono: ["our transaction, and", "what the contract says"],
    });
    const ways = [
      {
        y: 36,
        title: "The effect is there",
        mono: ["ours or somebody else's"],
        tag: "FOUND",
        then: { title: "Done", mono: ["nothing more is sent"] },
      },
      {
        y: 178,
        title: "It may still get in",
        mono: ["its time is not over"],
        tag: "OPEN",
        then: { title: "Send it again", mono: ["the same, higher fee"] },
      },
      {
        y: 320,
        title: "It never can",
        mono: ["it failed, or time is up"],
        tag: "DEAD",
        then: { title: "Build a new one", mono: ["stored before it is sent"] },
      },
    ];
    ways.forEach(({ y, then, ...verdict }, i) => {
      c.box({ x: 340, y, w: 260, h: 104, ...verdict });
      c.box({
        x: 690,
        y,
        w: 250,
        h: 104,
        tone: i ? "plain" : "accent",
        tag: i ? "ACT" : "END",
        ...then,
      });
      c.arrow(
        i === 1
          ? [
              [244, 230],
              [340, 230],
            ]
          : [
              [244, i ? 254 : 206],
              [292, i ? 254 : 206],
              [292, y + 52],
              [340, y + 52],
            ],
      );
      c.arrow(
        [
          [600, y + 52],
          [690, y + 52],
        ],
        { accent: !i },
      );
    });
    c.arrow(
      [
        [940, 230],
        [968, 230],
        [968, 484],
        [104, 484],
        [104, 292],
      ],
      { dashed: true },
    );
    c.arrow(
      [
        [815, 424],
        [815, 460],
        [164, 460],
        [164, 292],
      ],
      { dashed: true, label: "THEN LOOK AGAIN", at: [470, 448] },
    );
    c.sentence(524, [
      "A second transaction is built only when the first one can never run.",
      "So a call takes effect once, also if the process stops in between or two of them work on it.",
    ]);
    c.legend(578, [
      { swatch: "accent", text: "The effect is on the ledger" },
      { swatch: "plain", text: "What a pass finds and does" },
      { stroke: "dashed", text: "Next pass" },
    ]);
    return 634;
  },
};
