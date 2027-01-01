// The statuses of `docs/api/openapi.yaml`, moved as the server's workers do it.
import type { Box, Canvas, Diagram } from "../draw.ts";

const X = (column: number) => 36 + column * 194;
const CENTRE = (column: number) => X(column) + 76;

function state(
  c: Canvas,
  column: number,
  y: number,
  title: string,
  line: string,
  tone: Box["tone"] = "plain",
) {
  c.box({ x: X(column), y, w: 152, h: 80, title, mono: [line], tone });
}

/** Straight on to the state in column `to`. */
const on = (c: Canvas, from: number, to: number, y: number) =>
  c.arrow([
    [X(from) + 152, y + 40],
    [X(to), y + 40],
  ]);

/** A way off the line that can lead back to it. */
const aside = (c: Canvas, column: number, y: number) =>
  c.arrow(
    [
      [CENTRE(column), y + 80],
      [CENTRE(column), y + 160],
    ],
    { dashed: true, both: true },
  );

function deposit(c: Canvas, y: number) {
  c.frame(24, y, 952, 312, "INTO STELLAR");
  const top = y + 28;
  const low = top + 160;
  state(c, 0, top, "awaiting_funds", "nothing seen");
  state(c, 1, top, "confirming", "seen, not final");
  state(c, 2, top, "authorizing", "guardians sign");
  state(c, 3, top, "settling", "credit sent");
  state(c, 4, top, "completed", "tokens are yours", "accent");
  for (let i = 0; i < 4; i++) on(c, i, i + 1, top);

  state(c, 0, low, "expired", "nothing came", "quiet");
  state(c, 1, low, "on_hold", "waits, see why");
  state(c, 2, low, "action_required", "you act first");
  state(c, 3, low, "refunding", "going back");
  state(c, 4, low, "refunded", "returned to you", "quiet");
  for (let i = 0; i < 3; i++) aside(c, i, top);
  on(c, 2, 3, low);
  on(c, 3, 4, low);
  // A deposit too small or too old to be credited is refused from on_hold.
  c.arrow([
    [CENTRE(1), low + 80],
    [CENTRE(1), low + 102],
    [CENTRE(3), low + 102],
    [CENTRE(3), low + 80],
  ]);
}

function withdrawal(c: Canvas, y: number) {
  c.frame(24, y, 952, 288, "OUT OF STELLAR");
  const top = y + 28;
  const low = top + 160;
  state(c, 0, top, "awaiting_funds", "you have to sign");
  state(c, 2, top, "authorizing", "not sent yet");
  state(c, 3, top, "settling", "payment sent");
  state(c, 4, top, "completed", "coins are yours", "accent");
  on(c, 0, 2, top);
  on(c, 2, 3, top);
  on(c, 3, 4, top);

  state(c, 0, low, "expired", "never signed", "quiet");
  state(c, 1, low, "refunded", "you cancelled", "quiet");
  state(c, 2, low, "on_hold", "waits, see why");
  aside(c, 0, top);
  aside(c, 2, top);
  c.arrow([
    [CENTRE(2) - 40, top + 80],
    [CENTRE(2) - 40, top + 120],
    [CENTRE(1), top + 120],
    [CENTRE(1), low],
  ]);
}

export const transferStates: Diagram = {
  name: "transfer-states",
  title: "The states of a transfer",
  desc: "Into Stellar a transfer goes from awaiting_funds to confirming, authorizing, settling and completed. It can end as expired when nothing arrives, wait as on_hold or action_required, or go back through refunding to refunded. Out of Stellar it goes from awaiting_funds to authorizing, settling and completed. It can end as expired when the call is never made, or as refunded when you cancel before approval, and it can wait as on_hold.",
  draw(c) {
    deposit(c, 36);
    withdrawal(c, 380);
    c.sentence(706, [
      "A deposit can also be held while authorizing. An expired one goes on if funds arrive.",
      "Ether, SOL and STRK go back with your own key, as long as the vault has not taken them.",
    ]);
    c.legend(760, [
      { swatch: "accent", text: "Delivered" },
      { swatch: "quiet", text: "Ends another way" },
      { stroke: "solid", text: "Moves on" },
      { stroke: "dashed", text: "Can come back" },
    ]);
    return 816;
  },
};
