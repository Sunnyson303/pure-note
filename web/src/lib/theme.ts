// 主题读取、缓存、跟随系统。首屏逻辑与 public/theme-init.js 必须一致。

import { api } from "../api/client";

export type Theme = "system" | "light" | "dark";
export type Appearance = "light" | "dark";

export const THEMES: Theme[] = ["system", "light", "dark"];
export const THEME_LABEL: Record<Theme, string> = {
  system: "跟随系统",
  light: "浅色",
  dark: "深色",
};
export const THEME_KEY = "pure-note:theme";

let current: Theme = "system";
let watching = false;
const listeners = new Set<() => void>();

export function normalizeTheme(value: unknown): Theme {
  return value === "light" || value === "dark" || value === "system" ? value : "system";
}

export function resolveTheme(theme: Theme, systemDark: boolean): Appearance {
  if (theme === "system") return systemDark ? "dark" : "light";
  return theme;
}

function systemDark(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
  try {
    return window.matchMedia("(prefers-color-scheme: dark)").matches;
  } catch {
    return false;
  }
}

export function readInjectedTheme(): Theme | null {
  if (typeof document === "undefined") return null;
  const value = document.documentElement.getAttribute("data-pref");
  return value === "system" || value === "light" || value === "dark" ? value : null;
}

export function readCachedTheme(): Theme | null {
  try {
    const value = localStorage.getItem(THEME_KEY);
    return value === "system" || value === "light" || value === "dark" ? value : null;
  } catch {
    return null;
  }
}

export function applyAppearance(appearance: Appearance): void {
  if (typeof document === "undefined") return;
  document.documentElement.setAttribute("data-theme", appearance);
}

function notify(): void {
  for (const listener of listeners) listener();
}

export function subscribeTheme(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getTheme(): Theme {
  return current;
}

function setCurrent(theme: Theme): void {
  current = normalizeTheme(theme);
  applyAppearance(resolveTheme(current, systemDark()));
  try {
    localStorage.setItem(THEME_KEY, current);
  } catch {
    // 忽略存储失败
  }
  notify();
}

function watchSystem(): void {
  if (watching) return;
  watching = true;
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
  try {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", () => {
      if (current === "system") setCurrent("system");
    });
  } catch {
    // 没有 matchMedia 事件支持时忽略
  }
}

export async function initTheme(timeoutMs = 1500): Promise<void> {
  watchSystem();
  setCurrent(readInjectedTheme() ?? readCachedTheme() ?? "system");
  try {
    const timeout = new Promise<null>((resolve) => {
      setTimeout(() => resolve(null), timeoutMs);
    });
    const prefs = await Promise.race([api.getPreferences(), timeout]);
    if (prefs) setCurrent(normalizeTheme(prefs.theme));
  } catch {
    // 服务暂时不可用时沿用已生效的主题
  }
}

export async function chooseTheme(theme: Theme): Promise<void> {
  const next = normalizeTheme(theme);
  setCurrent(next);
  await api.setPreferences(next);
}
