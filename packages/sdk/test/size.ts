// What a page pays for the package, minified and gzipped: what it loads at once, and what
// each network adds when it is first used.
const measure = async (name: string, source: string) => {
  const entry = `${import.meta.dir}/.size.ts`;
  await Bun.write(entry, source);
  const built = await Bun.build({
    entrypoints: [entry],
    target: "browser",
    minify: true,
    splitting: true,
  });
  await Bun.file(entry).delete();
  const files = new Map<string, string>();
  for (const output of built.outputs)
    files.set(output.path.replace(/^\.\//, ""), await output.text());
  // Only what is imported at once: a network comes with `import()`.
  const loaded = new Set<string>();
  const load = (file: string) => {
    if (loaded.has(file)) return;
    loaded.add(file);
    for (const [, next] of files
      .get(file)!
      .matchAll(/(?:from|import)\s*"\.\/([^"]+)"/g))
      load(next!);
  };
  load(".size.js");
  const code = [...loaded].map((file) => files.get(file)).join("");
  console.log(
    `${name}: ${code.length} bytes, ${Bun.gzipSync(code).length} gzipped`,
  );
};

await measure("everything", `export * from "../src/index.ts";`);
await measure(
  "address check",
  `export { depositAddress, readVault } from "../src/index.ts";`,
);
// What a page that uses one network loads at most, shared parts included.
for (const network of ["ethereum", "solana", "starknet"]) {
  await measure(
    `${network}`,
    `export * from "../src/index.ts";
export * from "../src/vaults/transfer.ts";
export * from "../src/vaults/${network}.ts";`,
  );
}
