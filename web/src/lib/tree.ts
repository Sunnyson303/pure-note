// 页面树压平、祖先判断、拖拽落点与键盘移动计算。

import type { PageNode } from "../api/client";

export interface MoveSpec {
  parentId: string | null;
  place: { first?: boolean; after?: string; before?: string };
}

export function childrenIndex(nodes: PageNode[]): Map<string | null, PageNode[]> {
  const map = new Map<string | null, PageNode[]>();
  for (const node of nodes) {
    const list = map.get(node.parent_id);
    if (list) list.push(node);
    else map.set(node.parent_id, [node]);
  }
  return map;
}

export interface FlatRow {
  node: PageNode;
  depth: number;
  hasChildren: boolean;
}

export function flatten(nodes: PageNode[], expanded: Set<string>): FlatRow[] {
  const index = childrenIndex(nodes);
  const out: FlatRow[] = [];
  const seen = new Set<string>();
  const stack: { node: PageNode; depth: number }[] = [];
  for (const root of [...(index.get(null) ?? [])].reverse()) stack.push({ node: root, depth: 0 });
  while (stack.length > 0) {
    const item = stack.pop();
    if (!item || seen.has(item.node.id)) continue;
    seen.add(item.node.id);
    const children = index.get(item.node.id) ?? [];
    out.push({ node: item.node, depth: item.depth, hasChildren: children.length > 0 });
    if (expanded.has(item.node.id)) {
      for (const child of [...children].reverse()) {
        stack.push({ node: child, depth: item.depth + 1 });
      }
    }
  }
  return out;
}

/** ancestor 是否就是 id 本身或它的祖先。 */
export function isSelfOrAncestor(nodes: PageNode[], ancestor: string, id: string): boolean {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  let current: string | null = id;
  for (let i = 0; i < 1000 && current; i += 1) {
    if (current === ancestor) return true;
    current = byId.get(current)?.parent_id ?? null;
  }
  return false;
}

export type Zone = "before" | "inside" | "after";

export function zoneFromOffset(offsetY: number, height: number): Zone {
  const ratio = height <= 0 ? 0.5 : offsetY / height;
  if (ratio < 0.25) return "before";
  if (ratio > 0.75) return "after";
  return "inside";
}

export function computeMove(
  nodes: PageNode[],
  dragged: string,
  target: string,
  zone: Zone,
): MoveSpec | null {
  if (dragged === target) return null;
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const targetNode = byId.get(target);
  if (!targetNode) return null;
  if (isSelfOrAncestor(nodes, dragged, target)) return null;
  if (zone === "inside") return { parentId: target, place: {} };
  const siblings = childrenIndex(nodes).get(targetNode.parent_id) ?? [];
  const draggedIndex = siblings.findIndex((n) => n.id === dragged);
  const targetIndex = siblings.findIndex((n) => n.id === target);
  if (draggedIndex >= 0) {
    if (zone === "before" && draggedIndex === targetIndex - 1) return null;
    if (zone === "after" && draggedIndex === targetIndex + 1) return null;
  }
  return {
    parentId: targetNode.parent_id,
    place: zone === "before" ? { before: target } : { after: target },
  };
}

export type StepKind = "up" | "down" | "indent" | "outdent";

export function computeStep(nodes: PageNode[], id: string, kind: StepKind): MoveSpec | null {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const node = byId.get(id);
  if (!node) return null;
  const siblings = childrenIndex(nodes).get(node.parent_id) ?? [];
  const i = siblings.findIndex((n) => n.id === id);
  if (i < 0) return null;
  if (kind === "up") {
    const prev = siblings[i - 1];
    if (!prev) return null;
    return { parentId: node.parent_id, place: { before: prev.id } };
  }
  if (kind === "down") {
    const next = siblings[i + 1];
    if (!next) return null;
    return { parentId: node.parent_id, place: { after: next.id } };
  }
  if (kind === "indent") {
    const prev = siblings[i - 1];
    if (!prev) return null;
    return { parentId: prev.id, place: {} };
  }
  if (node.parent_id === null) return null;
  const parent = byId.get(node.parent_id);
  if (!parent) return null;
  return { parentId: parent.parent_id, place: { after: parent.id } };
}

export function availableSteps(
  nodes: PageNode[],
  id: string,
): Record<StepKind, boolean> {
  return {
    up: computeStep(nodes, id, "up") !== null,
    down: computeStep(nodes, id, "down") !== null,
    indent: computeStep(nodes, id, "indent") !== null,
    outdent: computeStep(nodes, id, "outdent") !== null,
  };
}
