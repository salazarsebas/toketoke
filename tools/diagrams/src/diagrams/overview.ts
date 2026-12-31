import type { Diagram } from "../draw.ts";

const ROWS = [
  {
    y: 200,
    mark: "bitcoin",
    network: "Bitcoin signet",
    tag: "SCRIPT",
    holds: "vault address",
    contract: "bridge",
    serves: "for Bitcoin",
    token: "tkBTC",
  },
  {
    y: 308,
    mark: "ethereum",
    network: "Ethereum Sepolia",
    tag: "CONTRACT",
    holds: "vault contract",
    contract: "gateway",
    serves: "for Ethereum",
    token: "tkETH",
  },
  {
    y: 416,
    mark: "solana",
    network: "Solana devnet",
    tag: "PROGRAM",
    holds: "vault account",
    contract: "gateway",
    serves: "for Solana",
    token: "tkSOL",
  },
  {
    y: 524,
    mark: "starknet",
    network: "Starknet Sepolia",
    tag: "CONTRACT",
    holds: "vault contract",
    contract: "gateway",
    serves: "for Starknet",
    token: "tkSTRK",
  },
] as const;

export const overview: Diagram = {
  name: "overview",
  title: "How toketoke is put together",
  desc: "Coins are locked on four test networks: at a vault address on Bitcoin signet, and in one vault each on Ethereum Sepolia, Solana devnet and Starknet Sepolia. In the middle 7 operators, of whom 5 sign, and 3 co-signers, of whom 2 sign, read the vaults and sign. On Stellar testnet the bridge contract (for Bitcoin, with bitcoin-client) and one gateway for each other vault check the signatures with guardian-registry and have an issuer each create tkBTC, tkETH, tkSOL and tkSTRK. A server with website, API and worker carries messages and holds no key that can move the reserve.",
  draw(c) {
    c.frame(24, 176, 210, 464, "COINS ARE LOCKED");
    c.frame(314, 176, 200, 464, "BOTH GROUPS SIGN");
    c.frame(596, 36, 380, 604, "STELLAR TESTNET: TOKENS", "stellar");

    c.box({
      x: 326,
      y: 48,
      w: 176,
      h: 102,
      tag: "API, WORKER, WEB",
      title: "Server",
      mono: ["carries messages", "no reserve key"],
    });
    c.box({
      x: 610,
      y: 48,
      w: 168,
      h: 102,
      tag: "CONTRACT",
      title: "bitcoin-client",
      mono: ["checks blocks"],
    });
    c.arrow(
      [
        [502, 99],
        [610, 99],
      ],
      { label: "HEADERS", at: [554, 88] },
    );

    ROWS.forEach((row, i) => {
      const middle = row.y + 46;
      c.box({
        x: 36,
        y: row.y,
        w: 186,
        h: 92,
        tag: row.tag,
        mark: row.mark,
        title: row.network,
        mono: [row.holds],
      });
      c.box({
        x: 610,
        y: row.y,
        w: 182,
        h: 92,
        tag: "CONTRACT",
        title: row.contract,
        mono: [row.serves],
      });
      c.box({
        x: 862,
        y: row.y,
        w: 100,
        h: 92,
        tag: "TOKEN",
        title: row.token,
      });
      c.arrow(
        [
          [222, middle],
          [314, middle],
        ],
        {
          both: true,
          ...(i === 0 && { label: "READ", at: [272, middle - 12] }),
        },
      );
      c.arrow(
        [
          [514, middle],
          [610, middle],
        ],
        {
          both: true,
          ...(i === 0 && { label: "SIGN", at: [554, middle - 12] }),
        },
      );
      c.arrow(
        [
          [792, middle],
          [862, middle],
        ],
        { label: "ISSUER", at: [827, middle - 12] },
      );
    });

    // One box, so that neither group seems to belong to some of the networks.
    c.box({ x: 326, y: 200, w: 176, h: 416, tone: "accent", title: "and" });
    for (const [y, title, line] of [
      [318, "7 operators", "5 must sign"],
      [496, "3 co-signers", "2 must sign"],
    ] as const) {
      c.text(414, y, title, {
        size: 17,
        weight: 700,
        color: "onAccent",
        anchor: "middle",
      });
      c.text(414, y + 22, line, {
        family: "mono",
        color: "onAccent",
        anchor: "middle",
      });
    }
    c.box({
      x: 790,
      y: 48,
      w: 172,
      h: 102,
      tag: "CONTRACT",
      title: "guardian-registry",
      mono: ["checks signatures"],
    });

    c.sentence(678, [
      "Coins are locked on the left, tokens exist on the right. Both groups sign for every network.",
    ]);
    c.legend(708, [
      { swatch: "accent", text: "Who signs" },
      { swatch: "plain", text: "Contract, vault, token or server" },
      { stroke: "solid", text: "Read, sign, create" },
    ]);
    return 768;
  },
};
