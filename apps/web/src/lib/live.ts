// A value from the API that is read again and again. When a read fails, the last
// value stays on screen together with the time it is from.
import { type Child, h, note } from "./dom.ts";
import { clock } from "./format.ts";

export interface Reading<T> {
  value: T | null;
  /** When the value on screen was read. */
  at: number | null;
  /** Set while reads fail: since when. */
  failingSince: number | null;
  error: unknown;
}

export function live<T>(
  read: () => Promise<T>,
  show: (reading: Reading<T>) => void,
  every = 15_000,
): () => Promise<void> {
  const state: Reading<T> = {
    value: null,
    at: null,
    failingSince: null,
    error: null,
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  const run = async () => {
    clearTimeout(timer);
    try {
      state.value = await read();
      state.at = Date.now();
      state.failingSince = null;
      state.error = null;
    } catch (error) {
      state.failingSince ??= Date.now();
      state.error = error;
    }
    show(state);
    timer = setTimeout(() => void (document.hidden ? later() : run()), every);
  };
  const later = () =>
    document.addEventListener("visibilitychange", () => void run(), {
      once: true,
    });
  void run();
  return run;
}

export function unavailable<T>(reading: Reading<T>, what: string): Child {
  if (!reading.failingSince) return null;
  return note(
    "warn",
    "alert",
    h(
      "p",
      { class: "stale" },
      h(
        "strong",
        {},
        `${what} unavailable since ${clock(reading.failingSince)}. `,
      ),
      reading.at
        ? `What you see was read at ${clock(reading.at)}.`
        : "There is nothing to show yet. This page keeps trying.",
    ),
  );
}
