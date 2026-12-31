import type { Diagram } from "../draw.ts";

export const bitcoinIn: Diagram = {
  name: "bitcoin-in",
  title: "Into Stellar from Bitcoin",
  desc: "You ask for a deposit address, your browser computes it again and you pay it from any wallet. The server brings block headers to the bitcoin-client contract on Stellar, which checks the proof of work and the block signature of signet. After 3 confirmations the operators read the payment and 5 of 7 sign. The server, or anybody, calls credit with the proof. The bridge asks bitcoin-client whether the payment is in a block, checks the signatures and creates tkBTC through the issuer.",
  draw(c) {
    const end = c.sequence(
      [
        { id: "you", title: "You", sub: "your browser" },
        { id: "bitcoin", title: "Bitcoin", sub: "signet", marks: ["bitcoin"] },
        { id: "operators", title: "Operators", sub: "5 of 7" },
        { id: "server", title: "Server", sub: "or anybody" },
        {
          id: "client",
          title: "bitcoin-client",
          sub: "on Stellar",
          marks: ["stellar"],
        },
        {
          id: "bridge",
          title: "bridge",
          sub: "on Stellar",
          marks: ["stellar"],
        },
      ],
      [
        { from: "you", to: "server", label: "ASK FOR ADDRESS" },
        { from: "server", to: "you", label: "DEPOSIT ADDRESS", dashed: true },
        { self: "you", lines: ["COMPUTE IT", "AGAIN"] },
        { from: "you", to: "bitcoin", label: "PAY, ANY WALLET" },
        { from: "server", to: "client", label: "BLOCK HEADERS" },
        {
          self: "client",
          lines: ["CHECKS WORK,", "SIGNET'S BLOCK", "SIGNATURE"],
        },
        { from: "operators", to: "bitcoin", label: "READ PAYMENT" },
        { self: "operators", lines: ["3 BLOCKS DEEP,", "5 OF 7 SIGN"] },
        { from: "operators", to: "server", label: "SIGNATURES" },
        { from: "server", to: "bridge", label: "CREDIT + PROOF" },
        { from: "bridge", to: "client", label: "IN A BLOCK?" },
        { from: "client", to: "bridge", label: "YES", dashed: true },
        { self: "bridge", lines: ["CREATES VIA", "THE ISSUER"] },
        { from: "bridge", to: "you", label: "TKBTC", accent: true },
      ],
    );
    c.sentence(end + 36, [
      "Here Stellar checks the other chain itself, and wants 5 of 7 operators as well.",
    ]);
    c.legend(end + 66, [
      { stroke: "solid", text: "Call or payment" },
      { stroke: "dashed", text: "Answer" },
      { stroke: "accent", text: "tkBTC to you" },
    ]);
    return end + 130;
  },
};
