// The ids on this page are the ones the site was built with. The server's are only compared.
import { api } from "../lib/api.ts";
import { settings } from "../lib/config.ts";
import { byId, fill, h, note } from "../lib/dom.ts";
import { live, unavailable } from "../lib/live.ts";

const { contracts } = settings();

live(
  () => api().getStatus(),
  (reading) => {
    const reported = reading.value?.contracts;
    const same =
      reported &&
      Object.entries(contracts).every(
        ([name, id]) => reported[name as keyof typeof reported] === id,
      );
    fill(
      byId("contracts"),
      unavailable(reading, "The server's addresses are"),
      reported
        ? same
          ? note("", "check", h("p", {}, "The server reports the same ids."))
          : note(
              "bad",
              "stop",
              h(
                "p",
                {},
                h("strong", {}, "The server reports other ids. "),
                "Use only the ones on this page or in the documentation.",
              ),
            )
        : null,
    );
  },
  60_000,
);
