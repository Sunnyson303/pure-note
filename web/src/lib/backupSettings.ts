// 设置页：自动备份的输入校验与文案。

import type { AutoBackupSettings, AutoBackupStatus } from "../api/client";

export const MIN_INTERVAL_HOURS = 1;
export const MAX_INTERVAL_HOURS = 720;
export const MIN_KEEP = 1;
export const MAX_KEEP = 100;

export function parseIntInRange(input: string, min: number, max: number): number | null {
  const trimmed = input.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const value = Number(trimmed);
  if (!Number.isSafeInteger(value) || value < min || value > max) return null;
  return value;
}

export function describeInterval(hours: number): string {
  if (hours === 24) return "每天一次";
  if (hours % 24 === 0) return `每 ${hours / 24} 天一次`;
  if (hours === 1) return "每小时一次";
  return `每 ${hours} 小时一次`;
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

export function formatBackupTime(ms: number, now: Date = new Date()): string {
  const d = new Date(ms);
  const time = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  if (
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate()
  ) {
    return `今天 ${time}`;
  }
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${time}`;
}

export function summarize(status: AutoBackupStatus, now: Date = new Date()): string {
  if (!status.settings.enabled) return `已关闭。现有 ${status.count} 份自动备份。`;
  const head = `${describeInterval(status.settings.interval_hours)}，保留最近 ${status.settings.keep} 份；`;
  let tail: string;
  if (status.last_error) tail = `最近一次失败：${status.last_error}`;
  else if (status.last_ok_ms !== null) tail = `上次备份 ${formatBackupTime(status.last_ok_ms, now)}`;
  else tail = "本次运行期间还没有备份";
  return `${head}${tail}；现有 ${status.count} 份。`;
}

export function formFromStatus(status: AutoBackupStatus): AutoBackupSettings {
  return {
    enabled: status.settings.enabled,
    interval_hours: status.settings.interval_hours,
    keep: status.settings.keep,
  };
}

export function sameSettings(a: AutoBackupSettings, b: AutoBackupSettings): boolean {
  return a.enabled === b.enabled && a.interval_hours === b.interval_hours && a.keep === b.keep;
}
