// Knows how to draw. The files in diagrams/ only say what is where.
import { embed, type Family, measure, type Weight } from "./fonts.ts";
import { type Mark, MARKS } from "./marks.ts";

export const WIDTH = 1000;

const THEMES = {
  light: {
    canvas: "#EFF2EE",
    box: "#FBFCFA",
    frame: "#E6EAE6",
    line: "#D3DAD5",
    ink: "#0B2A33",
    second: "#52676C",
    accent: "#1FD6B5",
    onAccent: "#04211F",
    accentLine: "#0A7A68",
  },
  dark: {
    canvas: "#0A1214",
    box: "#111C1F",
    frame: "#0C1618",
    line: "#223236",
    ink: "#E9F1EF",
    second: "#93A8AA",
    accent: "#2BE3C1",
    onAccent: "#04211F",
    accentLine: "#4FE8CB",
  },
};

export type Theme = keyof typeof THEMES;
type Color = keyof (typeof THEMES)["light"];
export type Point = [number, number];

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
  name: string;
}

interface TextStyle {
  family?: Family;
  size?: number;
  weight?: Weight;
  color?: Color;
  anchor?: "start" | "middle" | "end";
  spacing?: number;
  italic?: boolean;
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
  tag?: string;
  title: string;
  mono?: string[];
  mark?: Mark;
  tone?: "plain" | "accent" | "quiet";
}

export interface Line {
  label?: string;
  /** Where the middle of the label sits. */
  at?: Point;
  anchor?: "start" | "middle" | "end";
  dashed?: boolean;
  accent?: boolean;
  /** An arrow head at both ends. */
  both?: boolean;
}

export interface Actor {
  id: string;
  title: string;
  sub: string;
  marks?: Mark[];
}

export type Message =
  | {
      from: string;
      to: string;
      label: string;
      dashed?: boolean;
      accent?: boolean;
    }
  /** Something one of them does by itself, a few short lines. */
  | { self: string; lines: string[] };

export interface Cell {
  /** `main` is the trust that is left. */
  kind: "head" | "row" | "no" | "limited" | "can" | "main";
  title: string;
  sub?: string;
}

export type Key =
  | { swatch: "plain" | "accent" | "quiet" | "no" | "can"; text: string }
  | { stroke: "solid" | "dashed" | "accent"; text: string };

const FAMILIES: Record<Family, string> = {
  gothic: "'tk-gothic', system-ui, sans-serif",
  mono: "'tk-mono', ui-monospace, monospace",
};

const n = (v: number) => String(Math.round(v * 100) / 100);
const escape = (s: string) =>
  s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

export class Canvas {
  private readonly under: string[] = [];
  private readonly body: string[] = [];
  private readonly chars: Record<Family, Set<string>> = {
    gothic: new Set(),
    mono: new Set(),
  };
  private readonly words: Rect[] = [];
  private readonly boxes: Rect[] = [];
  private readonly segments: [Point, Point][] = [];

  constructor(private readonly theme: Theme) {}

  private c(color: Color) {
    return THEMES[this.theme][color];
  }

  rect(
    x: number,
    y: number,
    w: number,
    h: number,
    r: number,
    fill: Color | "none",
    stroke?: Color,
    under = false,
    extra = "",
  ) {
    const s = stroke ? ` stroke="${this.c(stroke)}"` : "";
    (under ? this.under : this.body).push(
      `<rect x="${n(x)}" y="${n(y)}" width="${n(w)}" height="${n(h)}" rx="${r}" fill="${fill === "none" ? "none" : this.c(fill)}"${s}${extra}/>`,
    );
  }

  text(x: number, y: number, value: string, style: TextStyle = {}) {
    const {
      family = "gothic",
      size = 13,
      weight = 400,
      color = "ink",
      anchor = "start",
      spacing = 0,
      italic = false,
    } = style;
    if (size < 11.5) throw new Error(`too small: ${value}`);
    for (const c of value) this.chars[family].add(c);
    const width = measure(value, family, size, weight, spacing);
    // Letter spacing also follows the last letter, which would shift the middle.
    const shift = anchor === "middle" ? spacing / 2 : 0;
    const left =
      anchor === "middle" ? x - width / 2 : anchor === "end" ? x - width : x;
    if (left < 8 || left + width > WIDTH - 8)
      throw new Error(`leaves the canvas: ${value}`);
    this.words.push({
      x: left,
      y: y - size * 0.72,
      w: width - spacing,
      h: size * 0.94,
      name: value,
    });
    this.body.push(
      `<text x="${n(x + shift)}" y="${n(y)}" font-family="${FAMILIES[family]}" font-size="${size}" font-weight="${weight}" fill="${this.c(color)}"${anchor === "start" ? "" : ` text-anchor="${anchor}"`}${spacing ? ` letter-spacing="${spacing}"` : ""}${italic ? ' font-style="italic"' : ""}>${escape(value)}</text>`,
    );
  }

  width(value: string, style: TextStyle = {}) {
    const { family = "gothic", size = 13, weight = 400, spacing = 0 } = style;
    return measure(value, family, size, weight, spacing);
  }

  /** Fails unless the text leaves a tenth of the room free. */
  fits(value: string, room: number, style: TextStyle) {
    const width = this.width(value, style);
    if (width > room * 0.9)
      throw new Error(`does not fit (${n(width)} in ${n(room)}): ${value}`);
  }

  mark(name: Mark, x: number, y: number, size: number, color: Color = "ink") {
    const paths = MARKS[name]
      .map(
        (p) =>
          `<path d="${p.d}"${"evenOdd" in p ? ' fill-rule="evenodd"' : ""}/>`,
      )
      .join("");
    this.body.push(
      `<g transform="translate(${n(x)} ${n(y)}) scale(${size / 24})" fill="${this.c(color)}">${paths}</g>`,
    );
  }

  /** A group of boxes. Its label sits on the line. */
  frame(
    x: number,
    y: number,
    w: number,
    h: number,
    label: string,
    mark?: Mark,
  ) {
    this.rect(x + 0.5, y + 0.5, w - 1, h - 1, 12, "frame", "line", true);
    const style: TextStyle = {
      family: "mono",
      size: 11.5,
      weight: 600,
      color: "second",
      spacing: 1,
    };
    const icon = mark ? 20 : 0;
    const width = this.width(label, style) + 19 + icon;
    this.rect(x + 16, y - 11, width, 23, 6, "canvas", "line");
    if (mark) this.mark(mark, x + 24, y - 7, 15);
    this.text(x + 26 + icon, y + 4.5, label, style);
  }

  box(b: Box) {
    const tone = b.tone ?? "plain";
    const accent = tone === "accent";
    const fill: Color =
      tone === "accent" ? "accent" : tone === "quiet" ? "frame" : "box";
    const ink: Color = accent ? "onAccent" : "ink";
    const second: Color = accent ? "onAccent" : "second";
    this.rect(
      b.x + 0.5,
      b.y + 0.5,
      b.w - 1,
      b.h - 1,
      9,
      fill,
      accent ? "accent" : tone === "quiet" ? "line" : "second",
      false,
      tone === "plain" ? ' stroke-opacity="0.55"' : "",
    );
    this.boxes.push({ x: b.x, y: b.y, w: b.w, h: b.h, name: b.title });
    if (b.tag) {
      const style: TextStyle = {
        family: "mono",
        size: 11.5,
        color: second,
        spacing: 0.8,
      };
      const width = this.width(b.tag, style) + 11;
      // Beside it there has to be room for the mark.
      if (width > b.w - (b.mark ? 48 : 20))
        throw new Error(`tag too wide: ${b.tag}`);
      this.rect(
        b.x + 10,
        b.y + 10,
        width,
        18,
        4,
        "none",
        second,
        false,
        ' stroke-opacity="0.45"',
      );
      this.text(b.x + 16, b.y + 23, b.tag, style);
    }
    if (b.mark) this.mark(b.mark, b.x + b.w - 29, b.y + 10, 19, ink);

    const mono = b.mono ?? [];
    const block = 17 + mono.length * 20;
    const top = b.tag ? b.y + 30 : b.y;
    const room = b.y + b.h - top;
    if (block + 6 > room) throw new Error(`too high: ${b.title}`);
    // Centred in what the tag leaves, a little high, where the eye puts it.
    let y = top + (room - block) / 2 + (b.tag ? 11.5 : 13.5);
    const title: TextStyle = {
      size: 17,
      weight: 700,
      color: ink,
      anchor: "middle",
    };
    this.fits(b.title, b.w, title);
    this.text(b.x + b.w / 2, y, b.title, title);
    for (const line of mono) {
      y += 20;
      const style: TextStyle = {
        family: "mono",
        size: 13,
        color: second,
        anchor: "middle",
      };
      this.fits(line, b.w, style);
      this.text(b.x + b.w / 2, y, line, style);
    }
  }

  /** One field of a table. */
  cell(x: number, y: number, w: number, h: number, cell: Cell) {
    const { kind, title, sub } = cell;
    const [fill, stroke]: [Color, Color?] = {
      head: ["box", "second"],
      row: ["frame", "line"],
      no: ["canvas", "line"],
      limited: ["box", "second"],
      can: ["box", "ink"],
      main: ["accent", "accent"],
    }[kind] as [Color, Color?];
    this.rect(
      x + 0.5,
      y + 0.5,
      w - 1,
      h - 1,
      7,
      fill,
      stroke,
      false,
      kind === "head" || kind === "limited" ? ' stroke-opacity="0.55"' : "",
    );
    this.boxes.push({ x, y, w, h, name: title });
    const main = kind === "main";
    const left = kind === "row";
    const anchor = left ? "start" : "middle";
    const at = left ? x + 14 : x + w / 2;
    const room = left ? w - 14 : w;
    const big: TextStyle = {
      size: kind === "head" ? 17 : 14,
      weight: kind === "no" ? 400 : 700,
      color: main ? "onAccent" : kind === "no" ? "second" : "ink",
      anchor,
    };
    const small: TextStyle = {
      family: "mono",
      size: 11.5,
      color: main ? "onAccent" : "second",
      anchor,
    };
    this.fits(title, room, big);
    this.text(at, y + h / 2 + (sub ? -3 : 5), title, big);
    if (!sub) return;
    this.fits(sub, room, small);
    this.text(at, y + h / 2 + 15, sub, small);
  }

  /** Orthogonal line with rounded corners and an arrow head at its end. */
  arrow(points: Point[], o: Line = {}) {
    const color: Color = o.accent ? "accentLine" : "second";
    const head = 8;
    const trimmed = points.map((p): Point => [...p]);
    const tip = (end: number, next: number) => {
      const a = points[next]!;
      const b = points[end]!;
      const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
      const [ux, uy] = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
      const back: Point = [b[0] - ux * head, b[1] - uy * head];
      trimmed[end] = [b[0] - ux * (head - 1), b[1] - uy * (head - 1)];
      this.body.push(
        `<path d="M${n(b[0])} ${n(b[1])}L${n(back[0] - uy * 4)} ${n(back[1] + ux * 4)}L${n(back[0] + uy * 4)} ${n(back[1] - ux * 4)}Z" fill="${this.c(color)}"/>`,
      );
    };
    tip(points.length - 1, points.length - 2);
    if (o.both) tip(0, 1);

    let d = `M${n(trimmed[0]![0])} ${n(trimmed[0]![1])}`;
    for (let i = 1; i < trimmed.length - 1; i++) {
      const [p, q, r] = [trimmed[i - 1]!, trimmed[i]!, trimmed[i + 1]!];
      const near = (to: Point): Point => {
        const length = Math.hypot(to[0] - q[0], to[1] - q[1]);
        const k = Math.min(8, length / 2) / length;
        return [q[0] + (to[0] - q[0]) * k, q[1] + (to[1] - q[1]) * k];
      };
      const [a, b] = [near(p), near(r)];
      d += `L${n(a[0])} ${n(a[1])}Q${n(q[0])} ${n(q[1])} ${n(b[0])} ${n(b[1])}`;
    }
    const last = trimmed.at(-1)!;
    d += `L${n(last[0])} ${n(last[1])}`;
    this.body.push(
      `<path d="${d}" fill="none" stroke="${this.c(color)}" stroke-width="${o.accent ? 2 : 1.3}"${o.dashed ? ' stroke-dasharray="5 4"' : ""}/>`,
    );
    for (let i = 1; i < points.length; i++)
      this.segments.push([points[i - 1]!, points[i]!]);
    if (o.label) {
      if (!o.at) throw new Error(`no place for ${o.label}`);
      this.label(o.at[0], o.at[1], o.label, o.anchor, o.accent);
    }
  }

  /** Small mono capitals on an arrow. */
  label(
    x: number,
    y: number,
    value: string,
    anchor: "start" | "middle" | "end" = "middle",
    accent = false,
  ) {
    this.text(x, y + 4, value, {
      family: "mono",
      size: 11.5,
      weight: accent ? 600 : 400,
      color: accent ? "accentLine" : "second",
      anchor,
      spacing: 0.8,
    });
  }

  /** A dashed line without a head: the life of a participant. */
  life(x: number, from: number, to: number) {
    this.under.push(
      `<path d="M${n(x)} ${n(from)}V${n(to)}" stroke="${this.c("line")}" stroke-width="1.3" stroke-dasharray="3 5"/>`,
    );
  }

  /** Who talks to whom, from top to bottom. Returns where it ends. */
  sequence(actors: Actor[], messages: Message[]): number {
    const [top, height, room] = [28, 82, 144];
    const gap = (WIDTH - 40 - room) / (actors.length - 1);
    const at = (id: string) => {
      const i = actors.findIndex((a) => a.id === id);
      if (i < 0) throw new Error(`nobody is called ${id}`);
      return 20 + room / 2 + i * gap;
    };
    const style: TextStyle = { family: "mono", size: 11.5, spacing: 0.8 };
    let y = top + height + 14;
    for (const m of messages) {
      if ("self" in m) {
        const x = at(m.self);
        // The last one has no room to its right.
        const side = m.self === actors.at(-1)!.id ? -1 : 1;
        const half = Math.max(9, m.lines.length * 8);
        y += half + 14;
        this.arrow([
          [x, y - half],
          [x + 22 * side, y - half],
          [x + 22 * side, y + half],
          [x, y + half],
        ]);
        m.lines.forEach((line, i) => {
          this.fits(line, gap - 32, style);
          this.label(
            x + 30 * side,
            y + (i - (m.lines.length - 1) / 2) * 16,
            line,
            side > 0 ? "start" : "end",
          );
        });
        y += half + 8;
      } else {
        const [a, b] = [at(m.from), at(m.to)];
        y += 38;
        this.fits(m.label, gap, style);
        this.arrow(
          [
            [a, y],
            [b, y],
          ],
          {
            dashed: m.dashed,
            accent: m.accent,
            label: m.label,
            // Next to the sender, clear of the lines of the others.
            at: [a + (Math.sign(b - a) * gap) / 2, y - 12],
          },
        );
        y += 4;
      }
    }
    const end = y + 26;
    for (const a of actors) {
      const x = at(a.id);
      this.life(x, top + height, end);
      this.rect(
        x - room / 2 + 0.5,
        top + 0.5,
        room - 1,
        height - 1,
        9,
        "box",
        "second",
        false,
        ' stroke-opacity="0.55"',
      );
      this.boxes.push({
        x: x - room / 2,
        y: top,
        w: room,
        h: height,
        name: a.title,
      });
      const marks = a.marks ?? [];
      marks.forEach((m, i) =>
        this.mark(m, x + room / 2 - 8 - (marks.length - i) * 16, top + 8, 13),
      );
      const title: TextStyle = { size: 17, weight: 700, anchor: "middle" };
      const sub: TextStyle = {
        family: "mono",
        size: 13,
        color: "second",
        anchor: "middle",
      };
      this.fits(a.title, room, title);
      this.fits(a.sub, room, sub);
      this.text(x, top + 44, a.title, title);
      this.text(x, top + 65, a.sub, sub);
    }
    return end;
  }

  /** The one sentence that says the point. */
  sentence(y: number, lines: string[]) {
    lines.forEach((line, i) =>
      this.text(WIDTH / 2, y + i * 24, line, {
        size: 16,
        color: "second",
        anchor: "middle",
        italic: true,
      }),
    );
  }

  legend(y: number, keys: Key[]) {
    this.body.push(
      `<path d="M32 ${n(y)}H${WIDTH - 32}" stroke="${this.c("line")}"/>`,
    );
    const middle = y + 30;
    this.label(32, middle, "LEGEND", "start");
    let x = 116;
    for (const key of keys) {
      if ("swatch" in key) {
        const fill: Color =
          key.swatch === "accent"
            ? "accent"
            : key.swatch === "quiet"
              ? "frame"
              : key.swatch === "no"
                ? "canvas"
                : "box";
        const stroke: Color =
          key.swatch === "accent"
            ? "accent"
            : key.swatch === "can"
              ? "ink"
              : key.swatch === "plain"
                ? "second"
                : "line";
        this.rect(x, middle - 7, 22, 14, 4, fill, stroke);
      } else {
        const color = key.stroke === "accent" ? "accentLine" : "second";
        this.body.push(
          `<path d="M${n(x)} ${n(middle)}h22" stroke="${this.c(color)}" stroke-width="${key.stroke === "accent" ? 2 : 1.3}"${key.stroke === "dashed" ? ' stroke-dasharray="5 4"' : ""}/>`,
        );
      }
      this.text(x + 31, middle + 4.5, key.text, { size: 13 });
      x += 31 + this.width(key.text, { size: 13 }) + 34;
    }
  }

  /** No text on a text, no line through a text or across a box. */
  private check() {
    const hit = (a: Rect, b: Rect) =>
      a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    this.words.forEach((a, i) =>
      this.words.slice(i + 1).forEach((b) => {
        if (hit(a, b)) throw new Error(`texts touch: ${a.name} / ${b.name}`);
      }),
    );
    for (const [a, b] of this.segments) {
      const line: Rect = {
        x: Math.min(a[0], b[0]),
        y: Math.min(a[1], b[1]),
        w: Math.abs(b[0] - a[0]) || 0.1,
        h: Math.abs(b[1] - a[1]) || 0.1,
        name: "line",
      };
      for (const w of this.words) {
        const wide = { ...w, x: w.x - 3, y: w.y - 3, w: w.w + 6, h: w.h + 6 };
        if (hit(line, wide)) throw new Error(`a line touches: ${w.name}`);
      }
      for (const box of this.boxes) {
        const inner = {
          ...box,
          x: box.x + 1,
          y: box.y + 1,
          w: box.w - 2,
          h: box.h - 2,
        };
        if (hit(line, inner)) throw new Error(`a line crosses: ${box.name}`);
      }
    }
  }

  async svg(height: number, title: string, desc: string): Promise<string> {
    this.check();
    const faces: string[] = [];
    for (const family of ["gothic", "mono"] as const) {
      const chars = this.chars[family];
      if (!chars.size) continue;
      const weights = family === "gothic" ? "400 700" : "200 800";
      faces.push(
        `@font-face{font-family:'tk-${family}';font-weight:${weights};src:url(${await embed(family, chars)}) format('woff2')}`,
      );
    }
    return [
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${height}" width="${WIDTH}" role="img" aria-labelledby="title desc">`,
      `<title id="title">${escape(title)}</title>`,
      `<desc id="desc">${escape(desc)}</desc>`,
      `<style>${faces.join("")}</style>`,
      `<rect width="${WIDTH}" height="${height}" rx="14" fill="${this.c("canvas")}"/>`,
      ...this.under,
      ...this.body,
      "</svg>",
      "",
    ].join("\n");
  }
}

export interface Diagram {
  name: string;
  title: string;
  desc: string;
  /** Draws and says how high it became. */
  draw: (c: Canvas) => number;
}
