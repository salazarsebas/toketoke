// `deposit_commit` of `crates/bitcoin/src/script.rs`, and the address of each
// vault as `packages/sdk/src/vaults` computes it.
import type { Diagram } from "../draw.ts";

const INPUTS = [
  ["Stellar network", "which network"],
  ["gateway", "which token"],
  ["Your account", "who gets it"],
  ["A number", "one per transfer"],
] as const;

const NETWORKS = [
  {
    mark: "ethereum",
    title: "Ethereum",
    how: "CREATE2",
    from: ["vault, commit,", "a fixed init code"],
    only: [
      "only the vault can",
      "make a contract there,",
      "which pays the vault",
    ],
  },
  {
    mark: "solana",
    title: "Solana",
    how: "PROGRAM ADDRESS",
    from: ['program, "deposit",', "vault, commit"],
    only: [
      "no private key exists,",
      "only the program signs,",
      "and sweeps to the vault",
    ],
  },
  {
    mark: "starknet",
    title: "Starknet",
    how: "CONTRACT ADDRESS",
    from: ["vault, class hash,", "coin, commit"],
    only: [
      "only the vault can",
      "deploy there, a class",
      "that pays the vault",
    ],
  },
] as const;

export const depositAddress: Diagram = {
  name: "deposit-address",
  title: "How a deposit address of Ethereum, Solana and Starknet comes about",
  desc: "The Stellar network, the gateway, your account and a number are hashed with SHA-256 into 32 bytes, the commit. From the commit and the vault each network gives one address: CREATE2 on Ethereum, a program address on Solana, a contract address on Starknet. On all three only the vault can take what is paid there, and it moves into the vault.",
  draw(c) {
    INPUTS.forEach(([title, line], i) => {
      const x = 24 + i * 244;
      c.box({ x, y: 28, w: 220, h: 80, title, mono: [line] });
      c.arrow([
        [x + 110, 108],
        [x + 110, 136],
        [500, 136],
        [500, 168],
      ]);
    });
    c.box({
      x: 340,
      y: 168,
      w: 320,
      h: 80,
      tone: "accent",
      title: "commit",
      mono: ["SHA-256, 32 bytes"],
    });
    NETWORKS.forEach((network, i) => {
      const x = 24 + i * 322;
      const centre = x + 154;
      c.arrow(
        centre === 500
          ? [
              [500, 248],
              [500, 320],
            ]
          : [
              [500, 248],
              [500, 280],
              [centre, 280],
              [centre, 320],
            ],
      );
      c.box({
        x,
        y: 320,
        w: 308,
        h: 120,
        tag: network.how,
        mark: network.mark,
        title: network.title,
        mono: [...network.from],
      });
      c.arrow([
        [centre, 440],
        [centre, 488],
      ]);
      c.box({
        x,
        y: 488,
        w: 308,
        h: 140,
        tone: "quiet",
        tag: "WHO CAN TAKE IT",
        title: "The vault",
        mono: [...network.only],
      });
    });
    c.sentence(670, [
      "Change your account and the address changes with it.",
      "What is paid there can only move into the vault.",
    ]);
    c.legend(720, [
      { swatch: "accent", text: "What the address stands for" },
      { swatch: "plain", text: "What goes in, and the address" },
      { swatch: "quiet", text: "Why the coins are safe there" },
    ]);
    return 776;
  },
};
