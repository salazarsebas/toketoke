/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unsafe-argument, @typescript-eslint/no-unsafe-assignment, @typescript-eslint/no-unsafe-call, @typescript-eslint/no-unsafe-member-access, @typescript-eslint/no-unsafe-return -- the parsed contract has no types, and it is our own file */
// The API reference, read from the OpenAPI file at build time.
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { parse } from "yaml";

type Node = Record<string, any>;

export interface Field {
  name: string;
  type: string;
  required: boolean;
  description: string;
}

export function reference(
  file = join(process.cwd(), "../../docs/api/openapi.yaml"),
) {
  const spec = parse(readFileSync(file, "utf8")) as Node;
  const resolve = (node: Node): Node =>
    node?.$ref
      ? resolve(
          (node.$ref as string)
            .slice(2)
            .split("/")
            .reduce((at, key) => at[key], spec),
        )
      : node;
  const typeName = (s: Node): string => {
    if (!s) return "";
    if (s.$ref) return (s.$ref as string).split("/").pop()!;
    if (s.oneOf) return (s.oneOf as Node[]).map(typeName).join(" or ");
    if (s.type === "array") return `list of ${typeName(s.items)}`;
    if (s.enum) return (s.enum as string[]).join(", ");
    return [s.type].flat().join(" or ");
  };
  const fields = (schema: Node): Field[] => {
    const s = resolve(schema);
    if (s.allOf) return (s.allOf as Node[]).flatMap(fields);
    return Object.entries((s.properties ?? {}) as Node).map(([name, p]) => ({
      name,
      type: typeName(p as Node),
      required: (s.required ?? []).includes(name),
      description: (p as Node).description ?? "",
    }));
  };
  const operations = Object.entries(spec.paths as Node).flatMap(
    ([path, item]) =>
      Object.entries(item as Node)
        .filter(([method]) => method === "get" || method === "post")
        .map(([method, op]: [string, Node]) => {
          const ok = resolve(op.responses["200"] ?? op.responses["201"]);
          const answer = ok?.content?.["application/json"]?.schema;
          return {
            method: method.toUpperCase(),
            path,
            summary: op.summary as string,
            description: (op.description ?? "") as string,
            parameters: ((op.parameters ?? []) as Node[])
              .map(resolve)
              .map((p) => ({
                name: p.name as string,
                type: `${p.in}, ${typeName(p.schema)}`,
                required: !!p.required,
                description: (p.description ?? "") as string,
              })),
            body: op.requestBody
              ? typeName(op.requestBody.content["application/json"].schema)
              : "",
            answer: answer?.$ref
              ? typeName(answer)
              : answer?.properties?.data
                ? `data: ${typeName(answer.properties.data)}`
                : typeName(answer),
          };
        }),
  );
  const schemas = Object.entries(spec.components.schemas as Node).map(
    ([name, s]) => ({
      name,
      description: ((s as Node).description ?? "") as string,
      type: typeName({ ...(s as Node), $ref: undefined }),
      fields: fields(s as Node),
    }),
  );
  return {
    version: spec.info.version as string,
    description: spec.info.description as string,
    operations,
    schemas,
  };
}

/** The little markdown the file uses: paragraphs and backticks. Tables are left out. */
export const paragraphs = (text: string): string[][] =>
  text
    .split(/\n\s*\n/)
    .filter(
      (p) => p.trim() && !p.trim().startsWith("|") && !p.trim().startsWith("-"),
    )
    .map((p) => p.replaceAll("**", "").replace(/\s+/g, " ").trim().split("`"));
