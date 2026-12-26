// 导入导出与恢复的文件判断、文案、下载触发、恢复后的重置标记。

export const BACKUP_URL = "/api/v1/backup";

let resetting = false;
const DRAFT_PREFIX = "pure-note:draft:";

export function isResetting(): boolean {
  return resetting;
}

export function prepareReset(): void {
  resetting = true;
  try {
    const keys: string[] = [];
    for (let i = 0; i < localStorage.length; i += 1) {
      const key = localStorage.key(i);
      if (key && key.startsWith(DRAFT_PREFIX)) keys.push(key);
    }
    for (const key of keys) localStorage.removeItem(key);
  } catch {
    // 存储不可用时忽略
  }
}

export function resetForTest(): void {
  resetting = false;
}

export function isImportable(name: string): boolean {
  const lower = name.toLowerCase();
  return lower.endsWith(".md") || lower.endsWith(".markdown") || lower.endsWith(".zip");
}

export function isBackupFile(name: string): boolean {
  return name.toLowerCase().endsWith(".zip");
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const rounded = (Math.round(value * 10) / 10).toFixed(1).replace(/\.0$/, "");
  return `${rounded} ${units[unit]}`;
}

export interface ImportSummaryLike {
  pages: number;
  images: number;
}

export function importSummary(report: ImportSummaryLike): string {
  return `已导入 ${report.pages} 个页面、${report.images} 张图片`;
}

export function limitNotes(notes: string[], limit = 5): { shown: string[]; rest: number } {
  return { shown: notes.slice(0, limit), rest: Math.max(0, notes.length - limit) };
}

export function startDownload(url: string): void {
  const a = document.createElement("a");
  a.href = url;
  a.download = "";
  a.rel = "noopener";
  document.body.appendChild(a);
  a.click();
  a.remove();
}

export function exportUrl(id: string): string {
  return `/api/v1/pages/${encodeURIComponent(id)}/export`;
}
