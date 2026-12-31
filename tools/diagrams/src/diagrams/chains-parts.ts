import type { Diagram } from "../draw.ts";
// The modules of `crates/chains/src/lib.rs`.
import type { Mark } from "../marks.ts";

const X = (i: number) => 40 + i * 187;

const CLIENTS: {
  title: string;
  tag: string;
  mono: string[];
  mark: Mark;
  network: string;
  server: string;
}[] = [
  {
    title: "stellar",
    tag: "RPC",
    mono: ["sends once,", "reads entries"],
    mark: "stellar",
    network: "Stellar",
    server: "RPC server",
  },
  {
    title: "btc",
    tag: "TWO KINDS",
    mono: ["reads blocks,", "sends payouts"],
    mark: "bitcoin",
    network: "Bitcoin",
    server: "Esplora or node",
  },
  {
    title: "ethereum",
    tag: "JSON-RPC",
    mono: ["counts what is", "finalized"],
    mark: "ethereum",
    network: "Ethereum",
    server: "any node",
  },
  {
    title: "solana",
    tag: "JSON-RPC",
    mono: ["counts what is", "finalized"],
    mark: "solana",
    network: "Solana",
    server: "any node",
  },
  {
    title: "starknet",
    tag: "JSON-RPC",
    mono: ["counts what L2", "accepted"],
    mark: "starknet",
    network: "Starknet",
    server: "any node",
  },
];

export const chainsParts: Diagram = {
  name: "chains-parts",
  title: "How toketoke-chains is put together",
  desc: "At the top are the views that server and guardian work with: bridge and gateway for the contracts on Stellar, proof and payout for Bitcoin, and vault, one interface for Ethereum, Solana and Starknet. Below is one client per network: stellar sends a call once and reads ledger entries, btc reads blocks from an Esplora server or a node, ethereum and solana count what is finalized, starknet counts what the second layer accepted. Each client talks to a server of its network, and waits and asks again when that server is busy.",
  draw(c) {
    c.frame(24, 36, 952, 336, "THIS CRATE");
    c.box({
      x: X(0),
      y: 62,
      w: 172,
      h: 104,
      tag: "TYPED",
      title: "bridge, gateway",
      mono: ["our contracts"],
    });
    c.box({
      x: X(1),
      y: 62,
      w: 172,
      h: 104,
      tag: "FOR BITCOIN",
      title: "proof, payout",
      mono: ["build and finish"],
    });
    c.box({
      x: X(2),
      y: 62,
      w: 546,
      h: 104,
      tone: "accent",
      tag: "ONE INTERFACE",
      title: "vault",
      mono: ["deposit addresses, deposits, sweeps and releases"],
    });
    CLIENTS.forEach((client, i) => {
      const [x, middle] = [X(i), X(i) + 86];
      c.arrow([
        [middle, 166],
        [middle, 228],
      ]);
      c.box({
        x,
        y: 228,
        w: 172,
        h: 124,
        tag: client.tag,
        title: client.title,
        mono: client.mono,
      });
      c.arrow(
        [
          [middle, 352],
          [middle, 424],
        ],
        { both: true },
      );
      c.box({
        x,
        y: 424,
        w: 172,
        h: 96,
        tone: "quiet",
        tag: "OUTSIDE",
        mark: client.mark,
        title: client.network,
        mono: [client.server],
      });
    });
    c.sentence(560, [
      "Server and guardian see one kind of vault, whatever network it is on.",
      "A client that is told to slow down waits and asks again.",
    ]);
    c.legend(614, [
      { swatch: "accent", text: "What three networks have in common" },
      { swatch: "plain", text: "Module" },
      { swatch: "quiet", text: "Server of a network" },
    ]);
    return 670;
  },
};
