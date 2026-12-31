// The marks of the four assets and of Stellar.
// Paths from @web3icons/core 4.1.1, MIT License, Copyright (c) 0xa3k5 and contributors
// (https://github.com/0xa3k5/web3icons). The marks themselves belong to their owners.
// Permission is hereby granted, free of charge, to any person obtaining a copy of this
// software and associated documentation files, to deal in the Software without restriction,
// provided that the above copyright notice and this permission notice are included in all
// copies or substantial portions. The Software is provided "as is", without warranty.

export type MarkName = "btc" | "eth" | "sol" | "strk" | "stellar";

/** Path data and whether it needs the even-odd rule, on a 24 by 24 grid. */
const PATHS: Record<MarkName, [string, boolean?][]> = {
  btc: [
    [
      "M18.763 10.236c.28-1.895-1.155-2.905-3.131-3.591l.64-2.553-1.56-.389-.623 2.49-1.245-.297.631-2.508L11.915 3l-.641 2.562-.992-.234v-.01l-2.157-.54-.415 1.668s1.155.272 1.137.28c.631.163.74.578.722.903l-.722 2.923.162.054-.171-.036-1.02 4.087c-.072.19-.27.478-.712.36.018.028-1.128-.27-1.128-.27l-.776 1.778 2.03.505 1.11.289-.65 2.59 1.56.387.632-2.562 1.254.324-.64 2.554 1.56.388.641-2.59c2.662.505 4.665.308 5.505-2.102.676-1.94-.037-3.05-1.435-3.79 1.02-.225 1.786-.902 1.985-2.282zm-3.564 4.999c-.479 1.94-3.745.884-4.8.63l.857-3.436c1.055.27 4.448.784 3.943 2.796zm.478-5.026c-.433 1.76-3.158.866-4.033.65l.775-3.113c.885.217 3.718.632 3.258 2.463",
    ],
  ],
  eth: [
    [
      "M12 3v6.65l5.625 2.516zm0 0-5.625 9.166L12 9.651zm0 13.477v4.522l5.625-7.784zM12 21v-4.523l-5.625-3.262z",
    ],
    ["m12 15.43 5.625-3.263L12 9.65zm-5.625-3.263L12 15.429V9.651z"],
    [
      "m12 15.429-5.625-3.263L12 3l5.625 9.166zM6.749 11.9l5.161-8.41v6.115zm-.077.23 5.238-2.327v5.364zm5.418-2.327v5.364l5.233-3.038zm0-.198 5.16 2.295-5.16-8.41z",
      true,
    ],
    [
      "M12 16.406 6.375 13.21 12 21l5.625-7.79zm-4.995-2.633 4.905 2.79v4.005zm5.085 2.79v4.005l4.905-6.795z",
      true,
    ],
  ],
  sol: [
    [
      "M18.413 7.901a.62.62 0 0 1-.411.164H3.58c-.512 0-.77-.585-.416-.928l2.368-2.284a.6.6 0 0 1 .41-.169h14.479c.517 0 .77.59.41.934zm0 11.257a.6.6 0 0 1-.411.158H3.58c-.512 0-.77-.58-.416-.923l2.368-2.289a.6.6 0 0 1 .41-.163h14.479c.517 0 .77.585.41.928zm0-8.685a.6.6 0 0 0-.411-.157H3.58c-.512 0-.77.58-.416.922l2.368 2.29a.62.62 0 0 0 .41.163h14.479c.517 0 .77-.585.41-.928z",
    ],
  ],
  strk: [
    [
      "M12 21a9 9 0 1 1 0-18 9 9 0 1 1 0 18m6.932-11.52c-.306-.77-.873-1.42-1.636-1.898a4.02 4.02 0 0 0-2.852-.51c-.515.1-1.014.292-1.452.547a6 6 0 0 0-1.165.89 9 9 0 0 0-.475.51l-.394.502-.61.81-.137.185c-.74.997-1.557 2.1-2.85 2.44-1.05.277-1.637.147-2.235.015a8 8 0 0 0-.52-.104 6.4 6.4 0 0 0 1.21 2.034c.532.6 1.197 1.146 2.052 1.506.842.367 1.9.5 2.89.3.993-.19 1.864-.65 2.567-1.181a9.2 9.2 0 0 0 1.758-1.783c.133-.175.204-.274.3-.41l.265-.395c.093-.122.182-.253.27-.383q.13-.197.266-.378l.055-.079c.34-.479.678-.956 1.067-1.397.207-.235.425-.46.682-.678.129-.105.267-.21.42-.302a2 2 0 0 1 .524-.24m-10.68-.287-.222.687a.102.102 0 0 1-.195-.002l-.211-.69a.45.45 0 0 0-.292-.295l-.686-.222a.102.102 0 0 1 .001-.195l.69-.212a.45.45 0 0 0 .296-.29l.222-.687c.03-.095.165-.094.194.001l.212.69a.45.45 0 0 0 .291.296l.687.222c.095.03.094.165-.002.194l-.69.212a.45.45 0 0 0-.295.291m8.314 7.717a1.025 1.025 0 1 1 0-2.051 1.025 1.025 0 0 1 0 2.05",
      true,
    ],
  ],
  stellar: [
    [
      "M5.826 12.849A6.7 6.7 0 0 1 6.6 8.772a6.4 6.4 0 0 1 2.255-2.374 6.04 6.04 0 0 1 3.088-.892 6.03 6.03 0 0 1 3.105.825l1.426-.758a7.35 7.35 0 0 0-7.933-.648 7.75 7.75 0 0 0-3.035 2.928 8.2 8.2 0 0 0-1.1 4.753c.022.283-.039.567-.173.817-.134.249-.335.45-.579.58L3 14.35v1.622l18-9.566v-1.62zM21 8.03 6.79 15.576 3 17.59v1.621l15.178-8.065q.053.425.053.855a6.7 6.7 0 0 1-.827 3.232 6.4 6.4 0 0 1-2.258 2.375c-.931.57-2 .879-3.092.89a6.03 6.03 0 0 1-3.107-.83l-.076.042-1.345.715a7.43 7.43 0 0 0 3.878 1.49 7.35 7.35 0 0 0 4.054-.841 7.75 7.75 0 0 0 3.035-2.925 8.2 8.2 0 0 0 1.1-4.759c-.02-.283.04-.566.174-.816a1.4 1.4 0 0 1 .578-.58L21 9.647z",
    ],
  ],
};

type Tree = [string, Record<string, string>, Tree[]?];

/** Starknet's mark is a disc with its sign cut out, so it sits on white and fills the circle. */
const inner = (name: MarkName): Tree[] => [
  ["circle", { class: `disc ${name}`, cx: "12", cy: "12", r: "12" }],
  ...PATHS[name].map(([d, odd]): Tree => [
    "path",
    {
      class: "glyph-of",
      d,
      ...(odd ? { "fill-rule": "evenodd" } : {}),
      ...(name === "strk"
        ? { transform: "translate(-4 -4) scale(1.3333)" }
        : name === "btc"
          ? { transform: "translate(-.6 0)" }
          : {}),
    },
  ]),
];

/** `on` adds the network as a badge, when it is not the asset's own. */
function tree(name: MarkName, on?: MarkName): Tree {
  const children = inner(name);
  if (on && on !== name)
    children.push([
      "g",
      { transform: "translate(13.5 13.5) scale(.5417)" },
      [
        ["circle", { class: "ring", cx: "12", cy: "12", r: "14.5" }],
        ...inner(on),
      ],
    ]);
  return [
    "svg",
    { class: `mark ${name}`, viewBox: "0 0 26 26", "aria-hidden": "true" },
    children,
  ];
}

const text = ([tag, attrs, children = []]: Tree): string =>
  `<${tag}${Object.entries(attrs)
    .map(([k, v]) => ` ${k}="${v}"`)
    .join("")}>${children.map(text).join("")}</${tag}>`;

/** For markup that is written when the site is built. */
export const markText = (name: MarkName, on?: MarkName): string =>
  text(tree(name, on));

function node([tag, attrs, children = []]: Tree): SVGElement {
  const element = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs)) element.setAttribute(k, v);
  element.append(...children.map(node));
  return element;
}

/** For the browser. The mark is decoration: write the symbol next to it. */
export const mark = (name: MarkName, on?: MarkName): SVGElement =>
  node(tree(name, on));
