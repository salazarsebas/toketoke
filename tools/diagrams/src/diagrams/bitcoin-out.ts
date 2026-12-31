import type { Diagram } from "../draw.ts";

export const bitcoinOut: Diagram = {
  name: "bitcoin-out",
  title: "Out of Stellar to Bitcoin",
  desc: "You request a withdrawal and your tokens go into escrow. The server, or after 2 hours anybody, calls approve: the bridge burns the tokens and writes the exact Bitcoin transaction. Operators and co-signers read it and sign that transaction and no other. It is sent to the Bitcoin network and pays your address. The proof that it was mined closes the withdrawal on Stellar.",
  draw(c) {
    const end = c.sequence(
      [
        { id: "you", title: "You", sub: "your wallet" },
        {
          id: "bridge",
          title: "bridge",
          sub: "on Stellar",
          marks: ["stellar"],
        },
        { id: "guardians", title: "Guardians", sub: "two groups" },
        { id: "server", title: "Server", sub: "or anybody" },
        { id: "bitcoin", title: "Bitcoin", sub: "signet", marks: ["bitcoin"] },
      ],
      [
        { from: "you", to: "bridge", label: "REQUEST" },
        { from: "server", to: "bridge", label: "APPROVE" },
        {
          self: "bridge",
          lines: ["BURNS TKBTC,", "WRITES THE", "TRANSACTION"],
        },
        { from: "guardians", to: "bridge", label: "READ IT" },
        { self: "guardians", lines: ["SIGN THAT ONE", "AND NO OTHER"] },
        { from: "guardians", to: "server", label: "SIGNATURES" },
        { from: "server", to: "bitcoin", label: "SEND IT" },
        { from: "bitcoin", to: "you", label: "BITCOIN", accent: true },
        { from: "server", to: "bridge", label: "SETTLE + PROOF" },
        { self: "bridge", lines: ["CHECKS THAT", "IT WAS MINED"] },
      ],
    );
    c.sentence(end + 36, [
      "You can take your tokens back until the bridge approves.",
      "A payout of 1 BTC or more waits 6 hours before that.",
    ]);
    c.legend(end + 90, [
      { stroke: "solid", text: "Call, read or send" },
      { stroke: "accent", text: "Bitcoin to your address" },
    ]);
    return end + 154;
  },
};
