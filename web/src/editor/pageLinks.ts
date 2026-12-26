// 页面链接纯逻辑：id 校验、触发词匹配、候选过滤、标题解析。

import type { PageNode } from "../api/client";

export const TRIGGERS = ["@", "[[", "【【"];
export const MAX_LABEL = 200;

export function isPageId(id: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(id);
}

export function cleanLabel(label: unknown): string {
  if (typeof label !== "string") return "";
  const collapsed = label.replace(/\r?\n|\r/g, " ");
  return collapsed.slice(0, MAX_LABEL);
}

export function prefixAllowed(before: string): boolean {
  if (before === "") return true;
  return !/[A-Za-z0-9._%+-]/.test(before);
}

export interface PageMatch {
  start: number;
  trigger: string;
  query: string;
}

export function findPageMatch(textBefore: string): PageMatch | null {
  let best: PageMatch | null = null;
  for (const trigger of TRIGGERS) {
    const start = textBefore.lastIndexOf(trigger);
    if (start < 0) continue;
    const query = textBefore.slice(start + trigger.length);
    if (/\s/.test(query) || TRIGGERS.some((t) => query.includes(t))) continue;
    if (trigger === "@") {
      const before = start > 0 ? textBefore.charAt(start - 1) : "";
      if (!prefixAllowed(before)) continue;
    }
    if (!best || start > best.start) best = { start, trigger, query };
  }
  return best;
}

export interface PageCandidate {
  id: string;
  title: string;
  icon: string | null;
  path: string;
}

export function displayTitle(title: string): string {
  const trimmed = title.trim();
  return trimmed === "" ? "无标题" : title;
}

export function filterPages(nodes: PageNode[], query: string, limit = 8): PageCandidate[] {
  const q = query.trim().toLowerCase();
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const scored: { node: PageNode; score: number; index: number }[] = [];
  nodes.forEach((node, index) => {
    const title = displayTitle(node.title).toLowerCase();
    let score: number;
    if (q === "") score = node.is_favorite ? 1 : 0;
    else if (title.startsWith(q)) score = 3;
    else if (title.includes(q)) score = 2;
    else return;
    scored.push({ node, score, index });
  });
  scored.sort((a, b) => b.score - a.score || a.index - b.index || 0);
  return scored.slice(0, limit).map(({ node }) => {
    const ancestors: string[] = [];
    let cur: PageNode | undefined = node;
    for (let depth = 0; depth < 50 && cur && cur.parent_id; depth += 1) {
      const parent: PageNode | undefined = byId.get(cur.parent_id);
      if (!parent) break;
      ancestors.unshift(displayTitle(parent.title));
      cur = parent;
    }
    return {
      id: node.id,
      title: displayTitle(node.title),
      icon: node.icon,
      path: ancestors.join(" / "),
    };
  });
}

export function resolveTitle(nodes: PageNode[], id: string, label: string): string {
  const live = nodes.find((node) => node.id === id);
  if (live) return displayTitle(live.title);
  return label && label.trim() !== "" ? label : "无标题";
}
