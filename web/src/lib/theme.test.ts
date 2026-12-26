// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api/client";
import {
  THEME_KEY,
  applyAppearance,
  getTheme,
  initTheme,
  normalizeTheme,
  readCachedTheme,
  readInjectedTheme,
  resolveTheme,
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
});

describe("主题来源与启动", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-pref");
    document.documentElement.removeAttribute("data-theme");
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
    vi.spyOn(api, "getPreferences").mockResolvedValue({ theme: "dark" });
    const listener = vi.fn();
    const unsubscribe = subscribeTheme(listener);
    await initTheme(500);
    expect(getTheme()).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(localStorage.getItem(THEME_KEY)).toBe("dark");
    expect(listener).toHaveBeenCalled();
    unsubscribe();
  });

  it("服务端失败时沿用注入或缓存的主题", async () => {
    document.documentElement.setAttribute("data-pref", "dark");
    vi.spyOn(api, "getPreferences").mockRejectedValue(new Error("offline"));
    await initTheme(500);
    expect(getTheme()).toBe("dark");
  });
});
