/** What the tests of the vaults need beside the programs: their keys, and time. */
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { keccak_256 } from "@noble/hashes/sha3.js";
import { Address, rpc, scValToNative, xdr } from "@stellar/stellar-sdk";

import {
  configDir,
  guardianName,
  writePrivate,
} from "../../../tools/deploy/src/keys.ts";
import type { Chain } from "../../../tools/deploy/src/stellar.ts";
import { encodeGroups } from "../../../tools/deploy/src/vaults/types.ts";
import { DATA } from "./regtest.ts";
import { randomKey } from "./routes.ts";
import { binary } from "./stack.ts";

interface Group {
  quorum: number;
  names: string[];
}
/** As the deployment writes it and `toketoke-guardian keys` reads it. */
export interface Groups {
  operators: Group;
  cosigners: Group;
  recovery: Group;
}

const file = (name: string) => join(configDir("lab"), `${name}.json`);
const read = <T>(name: string) =>
  JSON.parse(readFileSync(file(name), "utf8")) as T;

export const groupsOf = (asset: string) => read<Groups>(`${asset}-groups`);

export function groupsHash(asset: string): string {
  const g = groupsOf(asset);
  const names = (group: Group) =>
    group.names.map((name) => Buffer.from(name, "hex"));
  const encoded = encodeGroups({
    operators: names(g.operators),
    operatorQuorum: g.operators.quorum,
    cosigners: names(g.cosigners),
    cosignerQuorum: g.cosigners.quorum,
    recovery: names(g.recovery),
    recoveryQuorum: g.recovery.quorum,
  } as Parameters<typeof encodeGroups>[0]);
  return Buffer.from(keccak_256(encoded)).toString("hex");
}

/**
 * A new identity file with a new `message_key`, and all else that `like` has, so that the
 * guardian program can run with it. Returns the name that the vault will know it by.
 */
export function newIdentity(name: string, like?: string): string {
  const message_key = randomKey();
  writePrivate(file(name), { ...(like && read<object>(like)), message_key });
  return guardianName(message_key).toString("hex");
}

export const oldName = (identity: string) =>
  guardianName(read<{ message_key: string }>(identity).message_key).toString(
    "hex",
  );

async function guardian(args: string[]) {
  const child = Bun.spawn([binary("toketoke-guardian"), "keys", ...args], {
    stdout: "pipe",
    stderr: "pipe",
  });
  const [out, err, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  return { ok: code === 0, out, err };
}

/** The settings of the guardians, which `keys` takes the vaults from. */
const CONFIG = join(DATA, "guardians/all.config.json");

/** One step of a change of keys, ready to be shown, signed or sent. */
export function keys(
  step: "propose" | "accept" | "recover",
  gateway: string,
  asset: string,
  groups: Groups,
) {
  const path = join(DATA, `${asset}-${step}.json`);
  writeFileSync(path, JSON.stringify(groups));
  const args = [step, "--config", CONFIG, "--gateway", gateway];
  args.push("--groups", path);
  return {
    /** The time of the last sign of the guardians that the vault has seen. */
    async lastSign(): Promise<string> {
      const { ok, out, err } = await guardian(args);
      if (!ok) throw new Error(err);
      return /^last sign +(.+)$/m.exec(out)![1]!;
    },

    /**
     * Has each identity sign, and gives what brings the signatures to the vault, paid by
     * the account that the server uses on that network.
     */
    async sign(identities: string[]) {
      const expiry = String(Math.floor(Date.now() / 1000) + 3 * 86_400);
      const signed = [...args, "--expiry", expiry];
      for (const identity of identities) {
        const one = await guardian([
          ...args,
          ...["--expiry", expiry, "--identity", file(identity), "--sign"],
        ]);
        if (!one.ok) throw new Error(one.err);
        signed.push("--signature", /^--signature (\w+)$/m.exec(one.out)![1]!);
      }
      const payer = join(DATA, `${asset}-payer.key`);
      writeFileSync(payer, read<{ key: string }>(`${asset}-relayer`).key, {
        mode: 0o600,
      });
      return () => guardian([...signed, "--payer", payer]);
    },
  };
}

/** For a step that the vault only takes once a time has passed. */
export async function inTime(
  send: () => ReturnType<typeof guardian>,
  tick: () => Promise<unknown>,
) {
  for (let tries = 0; ; tries++) {
    await tick();
    const { ok, err } = await send();
    if (ok) return;
    if (tries === 60) throw new Error(err);
    await Bun.sleep(3000);
  }
}

/** The account and muxed id that the token's transfer event of `hash` names. */
export async function received(chain: Chain, token: string, hash: string) {
  const found = await chain.server.getTransaction(hash);
  if (found.status !== rpc.Api.GetTransactionStatus.SUCCESS)
    throw new Error(`${hash}: ${found.status}`);
  for (const event of found.events.contractEventsXdr.flat()) {
    if (!event.contractId) continue;
    const by = xdr.ScAddress.scAddressTypeContract(event.contractId);
    if (Address.fromScAddress(by).toString() !== token) continue;
    const { topics, data } = event.body.v0;
    const [name, , to] = topics.map((t) => scValToNative(t) as unknown);
    if (name === "transfer")
      return { to, ...(scValToNative(data) as object) } as {
        to: string;
        amount: bigint;
        to_muxed_id?: bigint;
      };
  }
  throw new Error(`no transfer of the token in ${hash}`);
}
