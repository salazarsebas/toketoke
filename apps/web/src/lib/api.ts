import { Toketoke } from "toketoke";

import { settings } from "./config.ts";
import { NETWORK } from "./network.ts";

let client: Toketoke | undefined;

export function api(): Toketoke {
  const { bridge, rpc } = settings();
  client ??= new Toketoke({
    baseUrl: location.origin,
    bitcoinNetwork: NETWORK,
    ...(bridge && { bridge }),
    rpc,
    routes: settings().routes,
  });
  return client;
}
