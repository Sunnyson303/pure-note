// 端到端冒烟：启动真实 pure-note-server，用本机 Chrome 走主流程。
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const BIN = process.env.PN_BIN ?? path.join(root, "target/debug/pure-note-server");
const CHROME =
  process.env.CHROME_PATH ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const PORT = Number(process.env.PN_PORT ?? 3311);
const BASE = `http://localhost:${PORT}`;

const results = [];
async function check(name, fn) {
  try {
    await fn();
    results.push(true);
    console.log(`PASS  ${name}`);
  } catch (e) {
    results.push(false);
    console.log(`FAIL  ${name}\n      ${String(e?.message ?? e).split("\n")[0]}`);
  }
}
const assert = (cond, msg) => {
  if (!cond) throw new Error(msg);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const dir = mkdtempSync(path.join(tmpdir(), "pn-e2e-smoke-"));
const server = spawn(BIN, ["--data", dir, "--port", String(PORT)], { stdio: "ignore" });
let browser;
let failed = false;
try {
  for (let i = 0; i < 80; i += 1) {
    try {
      const r = await fetch(`${BASE}/api/v1/health`);
      if (r.ok) break;
    } catch {
      // not ready yet
    }
    await sleep(100);
  }
  browser = await chromium.launch({ executablePath: CHROME, headless: true });
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });

  await check("打开首页显示空状态", async () => {
    await page.goto(`${BASE}/`, { waitUntil: "networkidle" });
    await page.waitForSelector('[data-testid="empty-state"]');
  });

  await check("新建第一个页面并显示标题输入框", async () => {
    await page.click('[data-testid="create-first"]');
    await page.waitForSelector('[data-testid="title-input"]');
  });

  await check("输入标题并保存", async () => {
    await page.fill('[data-testid="title-input"]', "我的新笔记");
    await page.waitForFunction(
      () => document.querySelector('[data-testid="save-status"]')?.textContent === "已保存",
      null,
      { timeout: 8000 },
    );
  });

  await check("在编辑器输入正文并保存到服务端", async () => {
    await page.click(".ProseMirror");
    await page.keyboard.type("这是正文内容");
    await page.waitForFunction(
      () => document.querySelector('[data-testid="save-status"]')?.textContent === "已保存",
      null,
      { timeout: 8000 },
    );
    const id = await page.evaluate(() => location.pathname.split("/")[2]);
    const r = await fetch(`${BASE}/api/v1/pages/${id}`);
    const data = await r.json();
    assert(data.content.includes("这是正文内容"), "服务端正文没有保存");
  });

  await check("侧边栏出现新建的页面", async () => {
    assert((await page.locator('[data-testid^="row-"]').count()) === 1, "侧边栏应有 1 行");
  });

  await check("斜杠菜单可插入标题块", async () => {
    await page.click(".ProseMirror");
    await page.keyboard.press("Control+End");
    await page.keyboard.press("Enter");
    await page.keyboard.type("/");
    await page.waitForSelector('[data-testid="slash-menu"]', { timeout: 5000 });
    await page.locator('[data-testid="slash-menu"] .slash-item').filter({ hasText: "标题 1" }).click();
    await page.keyboard.type("大标题");
    assert((await page.locator(".ProseMirror h1").count()) >= 1, "应生成 h1");
  });

  await check("Cmd/Ctrl+K 打开搜索并找到页面", async () => {
    await page.keyboard.press("Meta+k");
    await page.waitForSelector('[data-testid="search-input"]', { timeout: 3000 }).catch(async () => {
      await page.keyboard.press("Control+k");
      await page.waitForSelector('[data-testid="search-input"]');
    });
    await page.fill('[data-testid="search-input"]', "新笔记");
    await page.waitForSelector('[data-testid="search-item"]', { timeout: 5000 });
    assert(
      (await page.locator('[data-testid="search-title-text"]').first().innerText()).includes("新笔记"),
      "搜索结果标题不对",
    );
    await page.keyboard.press("Escape");
  });

  await check("主题切换到深色并持久化", async () => {
    await page.click('[data-testid="theme-dark"]');
    await page.waitForFunction(
      () => document.documentElement.getAttribute("data-theme") === "dark",
      null,
      { timeout: 3000 },
    );
    const prefs = await (await fetch(`${BASE}/api/v1/preferences`)).json();
    assert(prefs.theme === "dark", "主题没有写到服务端");
  });

  await check("删除页面进入回收站并可恢复", async () => {
    const tree = await (await fetch(`${BASE}/api/v1/tree`)).json();
    const id = tree[0].id;
    await page.evaluate(async (pageId) => {
      await fetch(`/api/v1/pages/${pageId}`, { method: "DELETE" });
    }, id);
    await page.goto(`${BASE}/trash`, { waitUntil: "networkidle" });
    await page.waitForSelector(`[data-testid="trash-${id}"]`);
    await page.locator(`[data-testid="trash-${id}"] button`, { hasText: "恢复" }).click();
    await page.waitForSelector('[data-testid="trash-empty"]', { timeout: 5000 });
    await page.goto(`${BASE}/p/${id}`, { waitUntil: "networkidle" });
    await page.waitForSelector('[data-testid="title-input"]');
  });

  await check("全程没有控制台错误", async () => {
    assert(errors.length === 0, errors.join(" | "));
  });
} catch (e) {
  failed = true;
  console.log(`e2e 中断： ${e?.stack ?? e}`);
}
try {
  if (browser) await browser.close();
} catch {
  // ignore
}
server.kill("SIGTERM");
await sleep(200);
try {
  rmSync(dir, { recursive: true, force: true });
} catch {
  // ignore
}
const passed = results.filter(Boolean).length;
const total = results.length;
if (failed || passed !== total) {
  console.log(`${total - passed}/${total} 项失败`);
  process.exit(1);
}
console.log(`全部 ${total} 项通过`);
