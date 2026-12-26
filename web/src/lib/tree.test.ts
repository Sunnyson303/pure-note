import { describe, expect, it } from "vitest";
import type { PageNode } from "../api/client";
import { availableSteps, childrenIndex, computeMove, computeStep, flatten, isSelfOrAncestor, zoneFromOffset } from "./tree";

function node(id: string, parent_id: string | null, extra: Partial<PageNode> = {}): PageNode {
  return {
    id,
    parent_id,
    title: id,
    icon: null,
    is_favorite: false,
    has_board: false,
    ...extra,
  };
}

const nodes: PageNode[] = [
  node("a", null),
  node("b", null),
  node("a1", "a"),
  node("a2", "a"),
  node("a1x", "a1"),
];

describe("页面树", () => {
  it("childrenIndex 保持服务端顺序", () => {
    expect(childrenIndex(nodes).get(null)!.map((n) => n.id)).toEqual(["a", "b"]);
    expect(childrenIndex(nodes).get("a")!.map((n) => n.id)).toEqual(["a1", "a2"]);
  });

  it("flatten 只展开 expanded 的节点并计算深度", () => {
    expect(flatten(nodes, new Set()).map((r) => r.node.id)).toEqual(["a", "b"]);
    expect(flatten(nodes, new Set(["a"])).map((r) => r.node.id)).toEqual(["a", "a1", "a2", "b"]);
    expect(flatten(nodes, new Set(["a", "a1"])).map((r) => [r.node.id, r.depth])).toEqual([
      ["a", 0],
      ["a1", 1],
      ["a1x", 2],
      ["a2", 1],
      ["b", 0],
    ]);
  });

  it("flatten 不会因数据成环而死循环", () => {
    const cyclic = [node("x", "y"), node("y", "x"), node("z", null)];
    const rows = flatten(cyclic, new Set(["x", "y"]));
    expect(rows.map((r) => r.node.id)).toEqual(["z"]);
  });

  it("isSelfOrAncestor 判断自身与祖先", () => {
    expect(isSelfOrAncestor(nodes, "a", "a")).toBe(true);
    expect(isSelfOrAncestor(nodes, "a", "a1x")).toBe(true);
    expect(isSelfOrAncestor(nodes, "a1", "a")).toBe(false);
    expect(isSelfOrAncestor(nodes, "b", "a1x")).toBe(false);
  });

  it("zoneFromOffset 25/75 分区", () => {
    expect(zoneFromOffset(0, 100)).toBe("before");
    expect(zoneFromOffset(24, 100)).toBe("before");
    expect(zoneFromOffset(25, 100)).toBe("inside");
    expect(zoneFromOffset(75, 100)).toBe("inside");
    expect(zoneFromOffset(76, 100)).toBe("after");
    expect(zoneFromOffset(0, 0)).toBe("inside");
  });
});

describe("computeMove", () => {
  it("拖到自身上或子树里返回 null", () => {
    expect(computeMove(nodes, "a", "a", "inside")).toBeNull();
    expect(computeMove(nodes, "a", "a1", "after")).toBeNull();
    expect(computeMove(nodes, "a", "missing", "inside")).toBeNull();
  });

  it("inside 成为目标的最后一个子页面", () => {
    expect(computeMove(nodes, "b", "a", "inside")).toEqual({ parentId: "a", place: {} });
  });

  it("before/after 生成同级位置", () => {
    expect(computeMove(nodes, "b", "a", "before")).toEqual({ parentId: null, place: { before: "a" } });
    expect(computeMove(nodes, "a", "b", "after")).toEqual({ parentId: null, place: { after: "b" } });
  });

  it("同父且顺序不变时返回 null", () => {
    expect(computeMove(nodes, "a", "b", "before")).toBeNull();
    expect(computeMove(nodes, "b", "a", "after")).toBeNull();
  });
});

describe("computeStep 与 availableSteps", () => {
  it("上下移、缩进、取消缩进", () => {
    expect(computeStep(nodes, "b", "up")).toEqual({ parentId: null, place: { before: "a" } });
    expect(computeStep(nodes, "a", "down")).toEqual({ parentId: null, place: { after: "b" } });
    expect(computeStep(nodes, "a", "up")).toBeNull();
    expect(computeStep(nodes, "b", "down")).toBeNull();
    expect(computeStep(nodes, "a2", "indent")).toEqual({ parentId: "a1", place: {} });
    expect(computeStep(nodes, "a1", "indent")).toBeNull();
    expect(computeStep(nodes, "a1", "outdent")).toEqual({ parentId: null, place: { after: "a" } });
    expect(computeStep(nodes, "a", "outdent")).toBeNull();
  });

  it("availableSteps 反映菜单可用状态", () => {
    expect(availableSteps(nodes, "a")).toEqual({ up: false, down: true, indent: false, outdent: false });
    expect(availableSteps(nodes, "a2")).toEqual({ up: true, down: false, indent: true, outdent: true });
  });
});
