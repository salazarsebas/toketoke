/** An RPC server between our programs and the real one, that a test can turn bad. */
/** The XDR of a value that is void. */
const NOTHING = "AAAAAQ==";

export type Mode = "honest" | "down" | "lies";

export function proxy(port: number, upstream: string) {
  const state = { mode: "honest" as Mode, lied: 0, refused: 0 };
  const server = Bun.serve({
    port,
    hostname: "127.0.0.1",
    async fetch(request) {
      if (state.mode === "down") {
        state.refused++;
        return new Response("down", { status: 503 });
      }
      const body = await request.text();
      const answer = await fetch(upstream, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body,
      });
      const reply = (await answer.json()) as {
        result?: { entries?: unknown[]; results?: { xdr: string }[] };
      };
      // It says that nothing is there, in stored entries and in what a
      // contract answers.
      if (state.mode === "lies" && reply.result?.entries?.length) {
        state.lied++;
        reply.result.entries = [];
      }
      if (state.mode === "lies" && reply.result?.results?.length) {
        state.lied++;
        reply.result.results[0]!.xdr = NOTHING;
      }
      return Response.json(reply, { status: answer.status });
    },
  });
  return {
    url: `http://127.0.0.1:${port}`,
    state,
    stop: () => server.stop(true),
  };
}
