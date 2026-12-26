// 设置页：本机浏览器访问的输入校验与文案。

import type { AccessInfo } from "../api/client";

export const DEFAULT_PORT = 3210;

export type AccessMode = "unavailable" | "editable" | "readonly";

export function accessMode(info: AccessInfo): AccessMode {
  if (!info.available) return "unavailable";
  return info.writable ? "editable" : "readonly";
}

export function parsePort(input: string): number | null {
  const trimmed = input.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const port = Number(trimmed);
  if (!Number.isSafeInteger(port) || port < 1024 || port > 65535) return null;
  return port;
}

export function statusText(info: AccessInfo): string {
  if (info.enabled && info.url) return `已开启，本机浏览器打开 ${info.url} 即可访问`;
  if (info.error) return `上次启动失败：${info.error}`;
  return "未开启。开启后可在本机浏览器访问 pure-note。";
}
