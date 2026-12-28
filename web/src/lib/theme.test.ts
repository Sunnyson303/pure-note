// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api/client";
import {
  ACCENTS,
  ACCENT_KEY,
  THEME_KEY,
  applyAccent,
  applyAppearance,
  chooseAccent,
  getAccent,
  getTheme,
  initTheme,
  normalizeAccent,
  normalizeTheme,
  readCachedAccent,
  readCachedTheme,
  readInjectedAccent,
  readInjectedTheme,
  resolveTheme,
  subscribeAccent,
  subscribeTheme,
} from "./theme";

describe("theme 纯函数", () => {
  it("normalizeTheme 不认识的一律 system", () => {
    expect(normalizeTheme("dark")).toBe("dark");
    expect(normalizeTheme("light")).toBe("light");
    expect(normalizeTheme("system")).toBe("system");
    expect(normalizeTheme("blue")).toBe("system");
    expect(normalizeTheme(null)).toBe("system");
  });

  it("resolveTheme 跟随系统", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });

  it("applyAppearance 写到 html[data-theme]", () => {
    applyAppearance("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    applyAppearance("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
  });

  it("有 6 个主题色，normalizeAccent 兜底 blue", () => {
    expect(ACCENTS.map((a) => a.id)).toEqual(["blue", "green", "purple", "orange", "pink", "red"]);
    expect(normalizeAccent("green")).toBe("green");
    expect(normalizeAccent("teal")).toBe("blue");
    expect(normalizeAccent(null)).toBe("blue");
  });

  it("applyAccent 写到 html[data-accent]", () => {
    applyAccent("purple");
    expect(document.documentElement.getAttribute("data-accent")).toBe("purple");
    applyAccent("red");
    expect(document.documentElement.getAttribute("data-accent")).toBe("red");
    applyAccent("nope" as never);
    expect(document.documentElement.getAttribute("data-accent")).toBe("blue");
  });
});

describe("主题来源与启动", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-pref");
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("data-accent");
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("readInjectedTheme / readCachedTheme 只认三个值", () => {
    document.documentElement.setAttribute("data-pref", "dark");
    expect(readInjectedTheme()).toBe("dark");
    document.documentElement.setAttribute("data-pref", "purple");
    expect(readInjectedTheme()).toBeNull();
    localStorage.setItem(THEME_KEY, "light");
    expect(readCachedTheme()).toBe("light");
    localStorage.setItem(THEME_KEY, "bad");
    expect(readCachedTheme()).toBeNull();
  });

  it("initTheme 优先服务端值并通知订阅者", async () => {
    document.documentElement.setAttribute("data-pref", "light");
    vi.spyOn(api, "getPreferences").mockResolvedValue({ theme: "dark", accent: "green" });
    const listener = vi.fn();
    const accentListener = vi.fn();
    const unsubscribe = subscribeTheme(listener);
    const unsubscribeAccent = subscribeAccent(accentListener);
    await initTheme(500);
    expect(getTheme()).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(localStorage.getItem(THEME_KEY)).toBe("dark");
    expect(getAccent()).toBe("green");
    expect(document.documentElement.getAttribute("data-accent")).toBe("green");
    expect(localStorage.getItem(ACCENT_KEY)).toBe("green");
    expect(listener).toHaveBeenCalled();
    expect(accentListener).toHaveBeenCalled();
    unsubscribe();
    unsubscribeAccent();
  });

  it("服务端失败时沿用注入或缓存的主题", async () => {
    document.documentElement.setAttribute("data-pref", "dark");
    vi.spyOn(api, "getPreferences").mockRejectedValue(new Error("offline"));
    await initTheme(500);
    expect(getTheme()).toBe("dark");
  });
});

describe("读取注入的主题色来源", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-accent");
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("readInjectedAccent / readCachedAccent 只认六个值", () => {
    document.documentElement.setAttribute("data-accent", "orange");
    expect(readInjectedAccent()).toBe("orange");
    document.documentElement.setAttribute("data-accent", "teal");
    expect(readInjectedAccent()).toBeNull();
    localStorage.setItem(ACCENT_KEY, "pink");
    expect(readCachedAccent()).toBe("pink");
    localStorage.setItem(ACCENT_KEY, "bad");
    expect(readCachedAccent()).toBeNull();
  });

  it("chooseAccent 立即生效并保存到服务端", async () => {
    const spy = vi.spyOn(api, "setPreferences").mockResolvedValue({ theme: "system", accent: "purple" });
    await chooseAccent("purple");
    expect(getAccent()).toBe("purple");
    expect(document.documentElement.getAttribute("data-accent")).toBe("purple");
    expect(spy).toHaveBeenCalledWith({ accent: "purple" });
  });

  it("chooseTheme 只提交 theme 字段", async () => {
    const spy = vi.spyOn(api, "setPreferences").mockResolvedValue({ theme: "light", accent: "blue" });
    await (await import("./theme")).chooseTheme("light");
    expect(spy).toHaveBeenCalledWith({ theme: "light" });
  });
});
