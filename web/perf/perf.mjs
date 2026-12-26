// 简单性能测量：首屏 JS 体积、打开页面、搜索 p95、内存。指标见 build.md 第 8 章。
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, statSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const BIN = process.env.PN_BIN ?? path.join(root, "target/release/pure-note-server");
const CHROME = process.env.CHROME_PATH ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const PORT = 3261;
const BASE = `http://localhost:${PORT}`;
const pagesArg = process.argv.indexOf("--pages");
const PAGES = pagesArg > 0 ? Number(process.argv[pagesArg + 1]) : 300;

const distAssets = path.join(root, "web/dist/assets");
let jsBytes = 0;
for (const name of readdirSync(distAssets)) {
  if (name.endsWith(".js")) jsBytes += statSync(path.join(distAssets, name)).size;
}
console.log(`首屏 JS：${(jsBytes / 1024 / 1024).toFixed(2)} MB`);
let failed = false;
if (jsBytes > 1_500_000) {
  console.log("FAIL  首屏 JS 超过 1.5MB");
  failed = true;
}

const dir = mkdtempSync(path.join(tmpdir(), "pn-perf-"));
const server = spawn(BIN, ["--data", dir, "--port", String(PORT)], { stdio: "ignore" });
let browser;
try {
  for (let i = 0; i < 100; i += 1) {
    try {
      if ((await fetch(`${BASE}/api/v1/health`)).ok) break;
    } catch {
      // wait
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  const api = async (p, init) => (await fetch(`${BASE}/api/v1${p}`, { ...init, headers: { "Content-Type": "application/json" } })).json();
  let parent = null;
  for (let i = 0; i < PAGES; i += 1) {
    const page = await api("/pages", { method: "POST", body: JSON.stringify({ parent_id: parent, title: `页面 ${i}`, plain_text: `第 ${i} 页 ` + "内容 ".repeat(100) }) });
    if (i % 20 === 0) parent = page.id;
  }
  const times = [];
  for (let i = 0; i < 20; i += 1) {
    const t = performance.now();
    await api(`/search?q=${encodeURIComponent("内容")}&limit=20`);
    times.push(performance.now() - t);
  }
  times.sort((a, b) => a - b);
  const p95 = times[Math.floor(times.length * 0.95)];
  console.log(`搜索 p95：${p95.toFixed(1)} ms（${PAGES} 页）`);
  if (p95 > 200) {
    console.log("FAIL  搜索 p95 超过 200ms");
    failed = true;
  }
  browser = await chromium.launch({ executablePath: CHROME, headless: true });
  const page = await browser.newPage();
  const t = performance.now();
  await page.goto(BASE, { waitUntil: "networkidle" });
  console.log(`首次打开：${(performance.now() - t).toFixed(0)} ms`);
  const heap = await page.evaluate(() => (performance as { memory?: { usedJSHeapSize: number } }).memory?.usedJSHeapSize ?? 0);
  if (heap) console.log(`JS 堆：${(heap / 1024 / 1024).toFixed(1)} MB`);
} finally {
  if (browser) await browser.close();
  server.kill("SIGTERM");
  try {
    rmSync(dir, { recursive: true, force: true });
  } catch {
    // ignore
  }
}
process.exit(failed ? 1 : 0);
