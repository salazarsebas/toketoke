// What a page pays for the package, minified and gzipped.
const measure = async (name: string, source: string) => {
  const entry = `${import.meta.dir}/.size.ts`;
  await Bun.write(entry, source);
  const built = await Bun.build({
    entrypoints: [entry],
    target: "browser",
    minify: true,
  });
  const code = new Uint8Array(await built.outputs[0]!.arrayBuffer());
  await Bun.file(entry).delete();
  console.log(
    `${name}: ${code.length} bytes, ${Bun.gzipSync(code).length} gzipped`,
  );
};
await measure("everything", `export * from "../src/index.ts";`);
await measure(
  "address check",
  `export { depositAddress, readVault } from "../src/index.ts";`,
);
