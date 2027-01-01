// The clients in `contracts/bridge/src/state.rs`, `contracts/gateway/src/lib.rs`,
// `contracts/escrow/src/lib.rs` and `contracts/issuer/src/lib.rs`.
import type { Diagram } from "../draw.ts";

export const contractsCalls: Diagram = {
  name: "contracts-calls",
  title: "Which contract calls which",
  desc: "For Bitcoin, the bridge asks bitcoin-client whether a payment is in the chain and the guardian-registry of the operators whether enough of them signed, and has its issuer create and burn tkBTC. For each other vault, a gateway asks the registries of the operators and of the co-signers, and has an issuer of its own create and burn tkETH, tkSOL or tkSTRK. For Thruput, the escrow asks the same two registries before it pays XLM back, and it has no issuer. Watchers can stop bridge, gateways and escrow, the council resumes them. Nobody can change the code or the limits. The council can change the smallest fees of a gateway and of the escrow, below a ceiling.",
  draw(c) {
    const box = { w: 196, h: 104, tag: "CONTRACT" };
    c.box({
      ...box,
      x: 24,
      y: 36,
      mark: "bitcoin",
      title: "bitcoin-client",
      mono: ["follows the blocks"],
    });
    c.box({
      ...box,
      x: 24,
      y: 200,
      title: "guardian-registry",
      mono: ["5 of 7 operators"],
    });
    c.box({
      ...box,
      x: 24,
      y: 364,
      title: "guardian-registry",
      mono: ["2 of 3 co-signers"],
    });
    for (const [y, title, mono, rules, token] of [
      [36, "bridge", "vault on Bitcoin", "for tkBTC", ["tkBTC"]],
      [
        364,
        "gateway",
        "one per other vault",
        "one per gateway",
        ["tkETH", "tkSOL", "tkSTRK"],
      ],
    ] as const) {
      const middle = y + 52;
      c.box({ ...box, x: 318, y, tone: "accent", title, mono: [mono] });
      c.box({ ...box, x: 592, y, title: "issuer", mono: [rules] });
      c.arrow(
        [
          [514, middle],
          [592, middle],
        ],
        { label: "MINT", at: [553, middle - 12] },
      );
      c.arrow([
        [788, middle],
        [850, middle],
      ]);
      c.box({
        x: 850,
        y,
        w: 126,
        h: 104,
        tag: "TOKEN",
        title: token[0],
        mono: token.slice(1),
      });
    }
    c.arrow(
      [
        [318, 88],
        [220, 88],
      ],
      { label: "PROVEN?", at: [269, 76] },
    );
    c.arrow(
      [
        [318, 416],
        [220, 416],
      ],
      { label: "SIGNED?", at: [269, 404] },
    );
    c.arrow([
      [366, 140],
      [366, 238],
      [220, 238],
    ]);
    c.arrow([
      [366, 364],
      [366, 266],
      [220, 266],
    ]);
    c.label(292, 252, "SIGNED?");
    c.box({
      x: 592,
      y: 200,
      w: 384,
      h: 104,
      tone: "quiet",
      tag: "ACCOUNTS",
      title: "Watchers and council",
      mono: ["stop, resume, name the watchers"],
    });
    c.arrow(
      [
        [592, 238],
        [466, 238],
        [466, 140],
      ],
      { dashed: true },
    );
    c.arrow(
      [
        [592, 266],
        [466, 266],
        [466, 364],
      ],
      { dashed: true },
    );
    c.box({
      ...box,
      x: 24,
      y: 528,
      tone: "quiet",
      tag: "AS ABOVE",
      title: "Both registries",
      mono: ["for the way back"],
    });
    c.box({
      ...box,
      x: 318,
      y: 528,
      tone: "accent",
      title: "escrow",
      mono: ["XLM for Thruput"],
    });
    c.box({
      x: 592,
      y: 528,
      w: 384,
      h: 104,
      tag: "TOKEN",
      title: "XLM",
      mono: ["kept while tkXLM exists on Thruput"],
    });
    c.arrow(
      [
        [318, 580],
        [220, 580],
      ],
      { label: "SIGNED?", at: [269, 568] },
    );
    c.arrow(
      [
        [514, 580],
        [592, 580],
      ],
      { label: "PAY", at: [553, 568] },
    );
    c.sentence(672, [
      "An issuer creates and burns its token on the word of one contract alone. Watchers can stop the escrow too.",
      "Nobody can change code or limits. The council sets the smallest fee, below a fixed ceiling.",
    ]);
    c.legend(726, [
      { swatch: "accent", text: "Holds the rules of a route" },
      { swatch: "plain", text: "Asked or told by it" },
      { stroke: "solid", text: "Calls" },
      { stroke: "dashed", text: "May stop" },
    ]);
    return 782;
  },
};
