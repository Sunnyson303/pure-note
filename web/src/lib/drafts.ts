// localStorage 草稿（键前缀 pure-note:draft:），含基准版本。

import type { Draft } from "./autosave";
import { isResetting } from "./transfer";

const PREFIX = "pure-note:draft:";

export interface StoredDraft {
  draft: Draft;
  baseVersion: number;
  savedAt: number;
}

export function saveDraft(pageId: string, draft: Draft | null, baseVersion: number): void {
  if (isResetting()) return;
  try {
    if (!draft || Object.keys(draft).length === 0) {
      localStorage.removeItem(PREFIX + pageId);
      return;
    }
    const stored: StoredDraft = { draft, baseVersion, savedAt: Date.now() };
    localStorage.setItem(PREFIX + pageId, JSON.stringify(stored));
  } catch {
    // 存储不可用时静默降级
  }
}

export function loadDraft(pageId: string): StoredDraft | null {
  try {
    const raw = localStorage.getItem(PREFIX + pageId);
    if (!raw) return null;
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return null;
    const record = value as Record<string, unknown>;
    if (typeof record.baseVersion !== "number") return null;
    if (typeof record.draft !== "object" || record.draft === null || Array.isArray(record.draft)) return null;
    return {
      draft: record.draft as Draft,
      baseVersion: record.baseVersion,
      savedAt: typeof record.savedAt === "number" ? record.savedAt : 0,
    };
  } catch {
    return null;
  }
}

export function clearDraft(pageId: string): void {
  saveDraft(pageId, null, 0);
}

export function draftDiffers(
  draft: Draft,
  page: { title?: string; props?: string | null; icon?: string | null; cover?: string | null; content?: string },
): boolean {
  const keys = ["title", "props", "icon", "cover", "content"] as const;
  for (const key of keys) {
    const value = draft[key];
    if (value === undefined) continue;
    const server = page[key];
    const normalized = server === null || server === undefined ? "" : server;
    if (value !== normalized) return true;
  }
  return false;
}
