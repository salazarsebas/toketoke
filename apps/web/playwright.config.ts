import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  // A lab build has its own spec, the others are written for signet.
  testMatch:
    process.env.PUBLIC_BITCOIN_NETWORK === "regtest"
      ? "lab.spec.ts"
      : ["a11y.spec.ts", "flow.spec.ts", "thruput.spec.ts", "weight.spec.ts"],
  workers: 1,
  timeout: 40_000,
  reporter: "line",
  use: { baseURL: "http://localhost:8799" },
  webServer: {
    command: "bun mock/server.ts 8799",
    url: "http://localhost:8799",
    reuseExistingServer: false,
  },
});
