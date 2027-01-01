import type { ThruputSettings } from "./pin.ts";

declare const __SETTINGS__: { thruput: ThruputSettings | null };

export const THRUPUT =
  typeof __SETTINGS__ === "undefined" ? null : __SETTINGS__.thruput;
