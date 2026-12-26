import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import openapiTS, { astToString } from "openapi-typescript";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");

const json = execFileSync(
  "cargo",
  ["run", "-q", "-p", "pure-note-server", "--", "--print-openapi"],
  { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
);

mkdirSync(path.join(root, "openapi"), { recursive: true });
writeFileSync(path.join(root, "openapi", "openapi.json"), json);

const schema = JSON.parse(json);
const ast = await openapiTS(schema);
const text = astToString(ast);
writeFileSync(
  path.join(root, "web", "src", "api", "schema.d.ts"),
  "// 此文件由 pnpm gen:api 生成，请勿手改。\n" + text,
);
console.log("已生成 openapi/openapi.json 与 web/src/api/schema.d.ts");
