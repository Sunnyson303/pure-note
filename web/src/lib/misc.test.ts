import { describe, expect, it } from "vitest";
import { foldCrumbs } from "./crumbs";
import { isImportable, isBackupFile, formatSize, importSummary, limitNotes, isResetting, prepareReset, resetForTest } from "./transfer";
import { clampWidth, pickSidebar } from "./sidebarPrefs";
import { gate, isNewPageShortcut, isSearchShortcut, resetGate, isCommand, COMMANDS } from "./commands";

describe("crumbs", () => {
  const mk = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `p${i}`, title: `页${i}`, icon: null }));
  it("不超过 4 级原样返回", () => {
    expect(foldCrumbs(mk(4)).map((i) => i.kind)).toEqual(["crumb", "crumb", "crumb", "crumb"]);
  });
  it("超过 4 级折叠中间", () => {
    const out = foldCrumbs(mk(6));
    expect(out.map((i) => i.kind)).toEqual(["crumb", "more", "crumb", "crumb"]);
    const more = out[1]!;
    expect(more.kind === "more" ? more.hidden.map((c) => c.id) : []).toEqual(["p1", "p2", "p3"]);
  });
});

describe("transfer", () => {
  it("isImportable / isBackupFile 不区分大小写", () => {
    expect(isImportable("a.MD")).toBe(true);
    expect(isImportable("a.markdown")).toBe(true);
    expect(isImportable("a.ZIP")).toBe(true);
    expect(isImportable("a.txt")).toBe(false);
    expect(isBackupFile("a.zip")).toBe(true);
    expect(isBackupFile("a.md")).toBe(false);
  });
  it("formatSize 使用 1024 进制并去掉 .0", () => {
    expect(formatSize(512)).toBe("512 B");
    expect(formatSize(1024)).toBe("1 KB");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(1024 * 1024)).toBe("1 MB");
  });
  it("importSummary / limitNotes", () => {
    expect(importSummary({ pages: 3, images: 1 })).toBe("已导入 3 个页面、1 张图片");
    const limited = limitNotes(["a", "b", "c", "d", "e", "f"], 5);
    expect(limited.shown).toEqual(["a", "b", "c", "d", "e"]);
    expect(limited.rest).toBe(1);
  });
  it("prepareReset 之后进入重置状态", () => {
    resetForTest();
    expect(isResetting()).toBe(false);
    prepareReset();
    expect(isResetting()).toBe(true);
    resetForTest();
    expect(isResetting()).toBe(false);
  });
});

describe("sidebarPrefs", () => {
  it("clampWidth 非有限数回默认，越界取边界", () => {
    expect(clampWidth(Number.NaN)).toBe(260);
    expect(clampWidth(100)).toBe(180);
    expect(clampWidth(1000)).toBe(480);
    expect(clampWidth(250.6)).toBe(251);
  });
  it("pickSidebar 本地 pending 时优先本地并要求补写", () => {
    const picked = pickSidebar({ width: 300, collapsed: false }, { width: 240, collapsed: true }, true);
    expect(picked).toEqual({ prefs: { width: 240, collapsed: true }, needsPush: true });
  });
  it("pickSidebar 用服务端宽度与本地收起状态", () => {
    const picked = pickSidebar({ width: 320, collapsed: false }, { width: 240, collapsed: true }, false);
    expect(picked).toEqual({ prefs: { width: 320, collapsed: true }, needsPush: false });
  });
  it("服务端读不到时用本地", () => {
    expect(pickSidebar(null, { width: 240, collapsed: false }, false).prefs.width).toBe(240);
  });
});

describe("commands", () => {
  it("白名单校验", () => {
    expect(COMMANDS).toEqual(["new-page", "search", "settings"]);
    expect(isCommand("new-page")).toBe(true);
    expect(isCommand("quit")).toBe(false);
  });
  it("gate 只拦不同来源 300ms 内的重复触发", () => {
    resetGate();
    expect(gate("search", "key", 1000)).toBe(true);
    expect(gate("search", "menu", 1100)).toBe(false);
    expect(gate("search", "menu", 1400)).toBe(true);
    expect(gate("search", "menu", 1450)).toBe(true);
    expect(gate("search", "key", 1460)).toBe(false);
  });
  it("isNewPageShortcut 区分桌面端与浏览器", () => {
    expect(isNewPageShortcut({ key: "n", code: "KeyN", metaKey: true }, true)).toBe(true);
    expect(isNewPageShortcut({ key: "n", code: "KeyN", metaKey: true }, false)).toBe(false);
    expect(isNewPageShortcut({ key: "n", code: "KeyN", metaKey: true, altKey: true }, true)).toBe(false);
    expect(isNewPageShortcut({ key: "n", code: "KeyN", ctrlKey: true, altKey: true }, false)).toBe(true);
    expect(isNewPageShortcut({ key: "n", code: "KeyN", metaKey: true, shiftKey: true }, true)).toBe(false);
    expect(isNewPageShortcut({ key: "˜", code: "KeyN", metaKey: true, altKey: true }, false)).toBe(true);
    expect(isNewPageShortcut({ key: "n", code: "KeyN", metaKey: true, isComposing: true }, true)).toBe(false);
  });
  it("isSearchShortcut 只认 Command+K", () => {
    expect(isSearchShortcut({ key: "k", code: "KeyK", metaKey: true })).toBe(true);
    expect(isSearchShortcut({ key: "k", code: "KeyK", ctrlKey: true })).toBe(false);
    expect(isSearchShortcut({ key: "k", code: "KeyK", metaKey: true, shiftKey: true })).toBe(false);
    expect(isSearchShortcut({ key: "k", code: "KeyK", metaKey: true, isComposing: true })).toBe(false);
  });
});
