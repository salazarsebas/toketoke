// `apps/server/src`: web.rs, api, relay.rs, work and routes.
import type { Diagram, Point } from "../draw.ts";

export const serverParts: Diagram = {
  name: "server-parts",
  title: "What is inside the server",
  desc: "One program with four parts. It serves the website and the API under /v1 to browsers and programs, and the relay under /relay/v1, where guardians learn what is new and hand in signatures. The worker reads the five networks, moves deposits into the vaults and sends credits and payouts. The parts talk through PostgreSQL alone, so any copy may stop at any moment. The keys of the server pay network fees and cannot move the reserve.",
  draw(c) {
    c.frame(256, 36, 456, 392, "ONE PROGRAM");
    const rows = [
      {
        y: 62,
        out: { tag: "ANYBODY", title: "Browser", mono: ["people"] },
        part: { tag: "FILES", title: "Website", mono: ["static pages"] },
      },
      {
        y: 184,
        out: { tag: "ANYBODY", title: "SDK, HTTP", mono: ["other programs"] },
        part: { tag: "/V1", title: "API", mono: ["transfers, quotes"] },
      },
      {
        y: 306,
        out: {
          tag: "10 PROGRAMS",
          title: "Guardians",
          mono: ["read and sign"],
        },
        part: {
          tag: "/RELAY/V1",
          title: "Relay",
          mono: ["collects signatures"],
        },
      },
    ];
    for (const { y, out, part } of rows) {
      c.box({ x: 24, y, w: 176, h: 104, tone: "quiet", ...out });
      c.box({ x: 272, y, w: 196, h: 104, ...part });
      c.arrow([
        [200, y + 52],
        [272, y + 52],
      ]);
    }
    c.box({
      x: 508,
      y: 62,
      w: 188,
      h: 348,
      tone: "accent",
      tag: "JOBS",
      title: "Worker",
      mono: [
        "reads the chains",
        "moves deposits",
        "asks for tokens",
        "sends payouts",
      ],
    });
    const networks = [
      ["Stellar", "stellar"],
      ["Bitcoin", "bitcoin"],
      ["Ethereum", "ethereum"],
      ["Solana", "solana"],
      ["Starknet", "starknet"],
    ] as const;
    networks.forEach(([title, mark], i) => {
      const y = 62 + i * 71;
      c.box({ x: 790, y, w: 186, h: 64, tone: "quiet", title });
      c.mark(mark, 804, y + 22, 20);
      c.arrow(
        [
          [696, y + 32],
          [790, y + 32],
        ],
        { both: true },
      );
    });
    c.box({
      x: 272,
      y: 490,
      w: 424,
      h: 88,
      tag: "POSTGRESQL",
      title: "Database",
      mono: ["transfers, signatures and jobs"],
    });
    for (const x of [370, 602])
      c.arrow(
        [
          [x, 428],
          [x, 490],
        ] as Point[],
        { both: true },
      );
    c.sentence(618, [
      "The parts talk through the database alone, so any copy may be stopped at any moment.",
      "The keys of the server pay network fees. None of them can move the reserve.",
    ]);
    c.legend(672, [
      { swatch: "accent", text: "Carries transfers forward" },
      { swatch: "plain", text: "Part of the server" },
      { swatch: "quiet", text: "Outside" },
    ]);
    return 728;
  },
};
