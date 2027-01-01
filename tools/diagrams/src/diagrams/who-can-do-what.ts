// From THREAT_MODEL.md and the contracts. A watcher is one operator or
// co-signer account.
import type { Cell, Diagram } from "../draw.ts";

const no: Cell = { kind: "no", title: "No" };
const can = (title: string, sub?: string): Cell => ({
  kind: "can",
  title,
  sub,
});
const limited = (title: string, sub?: string): Cell => ({
  kind: "limited",
  title,
  sub,
});
const main = (title: string, sub: string): Cell => ({
  kind: "main",
  title,
  sub,
});
const unsigned = can("Yes", "by not signing");
const down = limited("If it is down", "until one runs");

const HEADS: [string, string][] = [
  ["You", "your keys"],
  ["Operators", "5 of 7"],
  ["Co-signers", "2 of 3"],
  ["Both groups", "together"],
  ["One watcher", "1 of 10"],
  ["Server", "ours"],
];

/** What, then one cell for each of HEADS. */
const ROWS: [string, string | undefined, ...Cell[]][] = [
  [
    "Take coins",
    "Bitcoin vault",
    limited("Own deposit", "after 30 days"),
    no,
    no,
    main("All of it", "no limit holds"),
    no,
    no,
  ],
  [
    "Take coins",
    "ETH SOL STRK vaults",
    limited("Own deposit", "until swept"),
    no,
    no,
    main("Yes", "rate limited"),
    no,
    no,
  ],
  [
    "Unbacked tokens",
    "tkBTC",
    limited("Old deposit", "signers stall"),
    no,
    no,
    { kind: "no", title: "No", sub: "proof needed" },
    no,
    no,
  ],
  [
    "Unbacked tokens",
    "tkETH tkSOL tkSTRK",
    no,
    no,
    no,
    main("Yes", "rate limited"),
    no,
    no,
  ],
  [
    "Stop deposits",
    undefined,
    no,
    unsigned,
    can("Yes", "as watchers"),
    unsigned,
    limited("Yes", "until resumed"),
    down,
  ],
  [
    "Stop withdrawals",
    undefined,
    no,
    unsigned,
    unsigned,
    unsigned,
    limited("24 hours", "then 7 days"),
    down,
  ],
  ["Change a contract", undefined, no, no, no, no, no, no],
  ["Raise the fee", "above its ceiling", no, no, no, no, no, no],
  [
    "Replace guardians",
    "ETH SOL STRK vaults",
    no,
    no,
    no,
    main("Yes", "both sign"),
    no,
    no,
  ],
  [
    "Redirect coins",
    "where yours go",
    can("Yes", "you choose"),
    no,
    no,
    can("By theft", "sign it away"),
    no,
    limited("Wrong address", "check address"),
  ],
];

export const whoCanDoWhat: Diagram = {
  name: "who-can-do-what",
  title: "Who can do what",
  desc: "A table of what you, 5 of 7 operators, 2 of 3 co-signers, both groups together, one watcher and the server can do. Only both groups together can take coins from a vault: from the Bitcoin vault all of it, from the Ethereum, Solana and Starknet vaults at most the burst and then so much a day. Only both together can create unbacked tkETH, tkSOL and tkSTRK, within the issuer's limits; unbacked tkBTC needs a proof of a Bitcoin block, except that a depositor can take back a deposit that the signers never moved. A group can stop deposits and withdrawals by not signing; one watcher can stop deposits until the council resumes them and withdrawals for 24 hours. Nobody can change a contract or raise a fee above its ceiling. Both groups together can name the next guardians of the Ethereum, Solana and Starknet vaults. You can take back your own deposit: on Bitcoin after 30 days, elsewhere until the vault takes it. The server can show a wrong address to somebody who does not check it.",
  draw(c) {
    HEADS.forEach(([title, sub], i) =>
      c.cell(220 + i * 126, 28, 120, 64, { kind: "head", title, sub }),
    );
    ROWS.forEach(([title, sub, ...cells], row) => {
      const y = 100 + row * 62;
      c.cell(24, y, 190, 56, { kind: "row", title, sub });
      cells.forEach((cell, i) => c.cell(220 + i * 126, y, 120, 56, cell));
    });
    c.sentence(752, [
      "Neither group alone can take coins or create unbacked tokens. Both together can.",
      "Not shown: 2 of 3 recovery holders, for coins and guardians that have gone quiet.",
    ]);
    c.legend(806, [
      { swatch: "accent", text: "The trust that is left" },
      { swatch: "can", text: "Can" },
      { swatch: "plain", text: "Within limits" },
      { swatch: "no", text: "Cannot" },
    ]);
    return 862;
  },
};
