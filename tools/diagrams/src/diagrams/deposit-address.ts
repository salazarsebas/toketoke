// `deposit_commit` of `crates/bitcoin/src/script.rs`, and the address of each
// vault as `packages/sdk/src/vaults` computes it.
import type { Diagram } from "../draw.ts";

const INPUTS = [
  ["Stellar network", "which network"],
  ["gateway", "which token"],
  ["Your account", "and a memo, if any"],
  ["A number", "one per transfer"],
  ["Refund address", "who may undo it"],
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
      "which pays one of two",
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
      "and pays one of two",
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
      "that pays one of two",
    ],
  },
] as const;

export const depositAddress: Diagram = {
  name: "deposit-address",
  title: "How a deposit address of Ethereum, Solana and Starknet comes about",
  desc: "The Stellar network, the gateway, your account with a memo if there is one, a number and your refund address are hashed into 32 bytes, the commit. From the commit and the vault each network gives one address: CREATE2 on Ethereum, a program address on Solana, a contract address on Starknet. On all three only the vault can move what is paid there: into the vault when both groups of guardians signed, or to your refund address when you call.",
  draw(c) {
    INPUTS.forEach(([title, line], i) => {
      const x = 24 + i * 193;
      c.box({ x, y: 28, w: 180, h: 80, title, mono: [line] });
      c.arrow(
        x + 90 === 500
          ? [
              [500, 108],
              [500, 168],
            ]
          : [
              [x + 90, 108],
              [x + 90, 136],
              [500, 136],
              [500, 168],
            ],
      );
    });
    c.box({
      x: 340,
      y: 168,
      w: 320,
      h: 80,
      tone: "accent",
      title: "commit",
      mono: ["a hash, 32 bytes"],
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
        tag: "WHO CAN MOVE IT",
        title: "The vault",
        mono: [...network.only],
      });
    });
    c.sentence(670, [
      "Change your account and the address changes with it. What is paid there goes into the vault",
      "if both groups of guardians sign, or to your refund address if you ask. Nowhere else.",
    ]);
    c.legend(720, [
      { swatch: "accent", text: "What the address stands for" },
      { swatch: "plain", text: "What goes in, and the address" },
      { swatch: "quiet", text: "Why the coins are safe there" },
    ]);
    return 776;
  },
};
