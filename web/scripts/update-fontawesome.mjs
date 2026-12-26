// 下载固定版本的 Font Awesome Free，写入 src/assets/fontawesome/。
import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DEFAULT_VERSION = "7.3.1";
const here = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(here, "../src/assets/fontawesome");
const version = process.argv[2] ?? DEFAULT_VERSION;
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error(`版本号必须形如 7.3.1，收到 ${version}`);
}

function parseCategories(text) {
  const categories = [];
  let current = null;
  let mode = "";
  for (const line of text.split(/\r?\n/)) {
    if (/^[A-Za-z0-9_-]+:\s*$/.test(line)) {
      if (current) categories.push(current);
      current = { id: line.trim().slice(0, -1), label: "", icons: [] };
      mode = "";
    } else if (current) {
      const trimmed = line.trim();
      if (trimmed === "icons:") mode = "icons";
      else if (trimmed.startsWith("label:")) {
        current.label = trimmed.slice("label:".length).trim();
        mode = "";
      } else if (mode === "icons" && trimmed.startsWith("- ")) {
        current.icons.push(trimmed.slice(2).trim());
      }
    }
  }
  if (current) categories.push(current);
  return categories;
}

const tmp = mkdtempSync(path.join(tmpdir(), "fa-pack-"));
try {
  const packed = execFileSync(
    "npm",
    ["pack", `@fortawesome/fontawesome-free@${version}`, "--pack-destination", tmp],
    { encoding: "utf8" },
  )
    .trim()
    .split(/\r?\n/)
    .pop();
  const tgz = path.join(tmp, packed);
  execFileSync("tar", ["-xzf", tgz, "-C", tmp]);
  const pkg = path.join(tmp, "package");
  const pkgJson = JSON.parse(readFileSync(path.join(pkg, "package.json"), "utf8"));
  if (pkgJson.version !== version) throw new Error(`包版本 ${pkgJson.version} 与要求的 ${version} 不一致`);

  const families = JSON.parse(readFileSync(path.join(pkg, "metadata/icon-families.json"), "utf8"));
  const categories = parseCategories(readFileSync(path.join(pkg, "metadata/categories.yml"), "utf8"));

  const symbols = {};
  for (const style of ["solid", "regular", "brands"]) {
    const svg = readFileSync(path.join(pkg, `sprites/${style}.svg`), "utf8");
    symbols[style] = new Set([...svg.matchAll(/<symbol id="([^"]+)"/g)].map((m) => m[1]));
  }

  const nameCategories = new Map();
  categories.forEach((category, index) => {
    for (const name of category.icons) {
      const list = nameCategories.get(name) ?? [];
      list.push(index);
      nameCategories.set(name, list);
    }
  });

  const icons = [];
  const counts = { solid: 0, regular: 0, brands: 0 };
  const names = Object.keys(families).sort();
  for (const name of names) {
    const meta = families[name];
    const freeStyles = meta.familyStylesByLicense?.free ?? [];
    let letters = "";
    for (const entry of freeStyles) {
      if (entry.style === "solid") letters += "s";
      else if (entry.style === "regular") letters += "r";
      else if (entry.style === "brands") letters += "b";
      else continue;
      if (!symbols[entry.style]?.has(name)) {
        throw new Error(`${name} 声明了 ${entry.style}，但 sprite 里没有同名 symbol`);
      }
      counts[entry.style] += 1;
    }
    if (!letters) continue;
    icons.push([name, letters, meta.label ?? name, meta.search?.terms?.join(" ") ?? "", nameCategories.get(name) ?? []]);
  }
  for (const style of ["solid", "regular", "brands"]) {
    if (counts[style] !== symbols[style].size) {
      throw new Error(`${style} 索引条数 ${counts[style]} 与 sprite symbol 数 ${symbols[style].size} 不一致`);
    }
  }

  rmSync(outDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });
  for (const style of ["solid", "regular", "brands"]) {
    copyFileSync(path.join(pkg, `sprites/${style}.svg`), path.join(outDir, `${style}.svg`));
  }
  copyFileSync(path.join(pkg, "LICENSE.txt"), path.join(outDir, "LICENSE.txt"));
  writeFileSync(
    path.join(outDir, "icons.json"),
    JSON.stringify({
      version,
      categories: categories.map((c) => [c.id, c.label]),
      icons,
    }),
  );
  console.log(`Font Awesome Free ${version}：${icons.length} 个图标，${categories.length} 个分类`);
  if (!existsSync(path.join(outDir, "solid.svg"))) throw new Error("solid.svg 没有生成");
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
