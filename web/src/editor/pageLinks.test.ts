import { describe, expect, it } from "vitest";
import type { PageNode } from "../api/client";
import {
  cleanLabel,
  displayTitle,
  filterPages,
  findPageMatch,
  isPageId,
  prefixAllowed,
  resolveTitle,
} from "./pageLinks";

const id = "3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b";

function node(id: string, parent_id: string | null, title: string, extra: Partial<PageNode> = {}): PageNode {
  return { id, parent_id, title, icon: null, is_favorite: false, has_board: false, ...extra };
}

describe("页面 id 与触发词", () => {
  it("isPageId 只认小写 uuid", () => {
    expect(isPageId(id)).toBe(true);
    expect(isPageId(id.toUpperCase())).toBe(false);
    expect(isPageId("x")).toBe(false);
    expect(isPageId("3f2b8c1e5a4d4e6f9b1a0c2d3e4f5a6b")).toBe(false);
  });

  it("cleanLabel 换行变空格并截断 200 字符", () => {
    expect(cleanLabel("a\r\nb\nc")).toBe("a b c");
    expect(cleanLabel("字".repeat(300)).length).toBe(200);
    expect(cleanLabel(null)).toBe("");
    expect(cleanLabel(5)).toBe("");
  });

  it("prefixAllowed 在词字符之后不触发 @", () => {
    expect(prefixAllowed("")).toBe(true);
    expect(prefixAllowed("你")).toBe(true);
    expect(prefixAllowed(" ")).toBe(true);
    expect(prefixAllowed("a")).toBe(false);
    expect(prefixAllowed("_")).toBe(false);
  });

  it("findPageMatch 支持 @、[[、【【", () => {
    expect(findPageMatch("你好 @标题")).toEqual({ start: 3, trigger: "@", query: "标题" });
    expect(findPageMatch("见 [[页面")).toEqual({ start: 2, trigger: "[[", query: "页面" });
    expect(findPageMatch("看【【中文")).toEqual({ start: 1, trigger: "【【", query: "中文" });
    expect(findPageMatch("a@b")).toBeNull();
    expect(findPageMatch("word @a b")).toBeNull();
    expect(findPageMatch("普通文本")).toBeNull();
  });

  it("多个触发词取离光标最近的一个", () => {
    expect(findPageMatch("@a [[b")).toEqual({ start: 3, trigger: "[[", query: "b" });
    expect(findPageMatch("[[a @b")).toEqual({ start: 4, trigger: "@", query: "b" });
  });
});

describe("候选过滤", () => {
  const nodes = [
    node("a", null, "项目计划"),
    node("b", null, ""),
    node("c", "a", "计划总结", { is_favorite: true }),
    node("d", "a", "其他"),
  ];

  it("空查询按收藏优先，再按原顺序", () => {
    expect(filterPages(nodes, "").map((c) => c.id)).toEqual(["c", "a", "b", "d"]);
  });

  it("前缀优先于包含，空标题显示无标题", () => {
    const out = filterPages(nodes, "计划");
    expect(out.map((c) => c.id)).toEqual(["c", "a"]);
    expect(filterPages(nodes, "无标题")[0]!.id).toBe("b");
  });

  it("候选带祖先路径", () => {
    const out = filterPages(nodes, "总结");
    expect(out[0]!.path).toBe("项目计划");
    expect(out[0]!.title).toBe("计划总结");
  });

  it("limit 限制返回条数", () => {
    expect(filterPages(nodes, "", 2)).toHaveLength(2);
  });

  it("resolveTitle 优先实时标题，失效时回退快照", () => {
    expect(resolveTitle(nodes, "a", "旧标题")).toBe("项目计划");
    expect(resolveTitle(nodes, "gone", "快照")).toBe("快照");
    expect(resolveTitle(nodes, "gone", "")).toBe("无标题");
    expect(displayTitle("")).toBe("无标题");
  });
});
