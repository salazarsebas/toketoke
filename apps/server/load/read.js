/* global __ENV */
// One path, asked by 50 clients at once. run.sh names it in URL.
import { check } from "k6";
import http from "k6/http";

export const options = {
  vus: 50,
  duration: "15s",
  summaryTrendStats: ["med", "p(95)", "p(99)"],
  discardResponseBodies: true,
};

export default function () {
  check(http.get(__ENV.URL), { ok: (r) => r.status === 200 });
}
