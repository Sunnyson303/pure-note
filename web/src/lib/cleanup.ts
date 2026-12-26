// 设置页：附件清理文案。

import type { CleanupResult, UnusedAttachments } from "../api/client";
import { formatSize } from "./transfer";

export function hasCleanupWork(u: UnusedAttachments): boolean {
  return u.unused > 0 || u.orphan_files > 0;
}

export function confirmCleanupText(u: UnusedAttachments): string {
  return `将永久删除 ${u.unused + u.orphan_files} 个文件，共 ${formatSize(u.unused_bytes + u.orphan_bytes)}，删除后无法恢复。`;
}

export function describeUnused(u: UnusedAttachments): string {
  if (!hasCleanupWork(u)) {
    return `共 ${u.total} 条附件记录，在用 ${u.in_use} 条；没有可以清理的附件${
      u.protected > 0 ? `（${u.protected} 个在 24 小时保护期内）` : ""
    }。`;
  }
  return `共 ${u.total} 条附件记录，在用 ${u.in_use} 条；可清理 ${u.unused} 个未使用附件（${formatSize(
    u.unused_bytes,
  )}），无记录的多余文件 ${u.orphan_files} 个（${formatSize(u.orphan_bytes)}）；${
    u.protected
  } 个在 24 小时保护期内。`;
}

export function describeCleanup(result: CleanupResult): string {
  const base = `已删除 ${result.removed} 个未使用的附件和 ${result.orphans_removed} 个多余文件，释放 ${formatSize(
    result.freed_bytes,
  )}。`;
  if (result.failed > 0) return `${base}有 ${result.failed} 个文件删除失败，请检查权限。`;
  return base;
}
