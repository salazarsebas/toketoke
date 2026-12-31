// `agreed`, `sign` and the journal of `crates/guardian/src`.
import type { Diagram } from "../draw.ts";

export const guardianChecks: Diagram = {
  name: "guardian-checks",
  title: "What a guardian does before it signs",
  desc: "The server says where to look and is not believed. The guardian reads Stellar and the network of the vault through two pairs of servers. With each pair it makes every check on its own. Both results have to be the same. Then it asks its journal whether this key ever signed something that contradicts. Only then does it sign, and hands the signature to the server. In every other case it signs nothing and prints why.",
  draw(c) {
    c.box({
      x: 24,
      y: 150,
      w: 166,
      h: 104,
      tone: "quiet",
      tag: "NOT BELIEVED",
      title: "Server",
      mono: ["says what is new"],
    });
    for (const [i, name] of ["FIRST", "SECOND"].entries()) {
      const y = 36 + i * 190;
      const middle = y + 82;
      c.frame(246, y, 250, 148, `${name} PAIR`);
      for (const [x, title] of [
        [262, "Stellar"],
        [376, "Vault"],
      ] as const)
        c.box({
          x,
          y: y + 30,
          w: 104,
          h: 104,
          tag: "READ",
          title,
          mono: [`server ${i + 1}`],
        });
      c.box({
        x: 546,
        y: y + 30,
        w: 160,
        h: 104,
        tag: "ALONE",
        title: "Every check",
        mono: [`with pair ${i + 1}`],
      });
      c.arrow([
        [496, middle],
        [546, middle],
      ]);
      c.arrow([
        [190, i ? 216 : 188],
        [218, i ? 216 : 188],
        [218, middle],
        [246, middle],
      ]);
      const turn = i ? 742 : 726;
      c.arrow([
        [706, middle],
        [turn, middle],
        [turn, i ? 92 : 68],
        [762, i ? 92 : 68],
      ]);
    }
    c.box({
      x: 762,
      y: 36,
      w: 214,
      h: 88,
      tag: "COMPARE",
      title: "The same result",
      mono: ["and the same time"],
    });
    c.box({
      x: 762,
      y: 168,
      w: 214,
      h: 88,
      tag: "JOURNAL",
      title: "No contradiction",
      mono: ["of this key, ever"],
    });
    c.box({
      x: 762,
      y: 300,
      w: 214,
      h: 88,
      tone: "accent",
      tag: "KEY",
      title: "Signature",
      mono: ["written down first"],
    });
    c.arrow([
      [869, 124],
      [869, 168],
    ]);
    c.arrow([
      [869, 256],
      [869, 300],
    ]);
    c.arrow(
      [
        [869, 388],
        [869, 420],
        [107, 420],
        [107, 254],
      ],
      { accent: true, label: "HANDED IN", at: [480, 408] },
    );
    c.sentence(464, [
      "One lying server is not enough: two pairs have to say the same.",
      "If anything is missing, the guardian signs nothing and prints why.",
    ]);
    c.legend(518, [
      { swatch: "accent", text: "What leaves the guardian" },
      { swatch: "plain", text: "Has to pass" },
      { swatch: "quiet", text: "Only says where to look" },
    ]);
    return 574;
  },
};
