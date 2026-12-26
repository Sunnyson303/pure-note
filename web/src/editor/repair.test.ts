// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { editorSchema, loadContent, repairDoc } from "./repair";

const valid = {
  type: "doc",
  content: [{ type: "paragraph", content: [{ type: "text", text: "你好" }] }],
};

describe("loadContent", () => {
  it("非法 JSON、数组、空对象、非 doc 都返回空串", () => {
    expect(loadContent("bad")).toBe("");
    expect(loadContent("[]")).toBe("");
    expect(loadContent("{}")).toBe("");
    expect(loadContent('{"type":"paragraph"}')).toBe("");
  });

  it("合法文档原样返回", () => {
    const out = loadContent(JSON.stringify(valid));
    expect(out).toEqual(valid);
  });
});

describe("repairDoc", () => {
  it("合法文档不标记 repaired", () => {
    const result = repairDoc(editorSchema(), valid);
    expect(result.repaired).toBe(false);
    expect(result.doc).toEqual(valid);
  });

  it("顶层行内节点包进段落，相邻行内节点合并", () => {
    const result = repairDoc(editorSchema(), {
      type: "doc",
      content: [{ type: "text", text: "a" }, { type: "text", text: "b" }],
    });
    expect(result.repaired).toBe(true);
    const first = result.doc.content?.[0];
    expect(first?.type).toBe("paragraph");
    expect(first?.content?.map((n) => n.text)).toEqual(["a", "b"]);
  });

  it("未知节点类型被跳过，段落里套块只留文字", () => {
    const result = repairDoc(editorSchema(), {
      type: "doc",
      content: [
        { type: "unknownThing", content: [{ type: "text", text: "nope" }] } as never,
        {
          type: "paragraph",
          content: [{ type: "paragraph", content: [{ type: "text", text: "内层" }] }] as never,
        },
      ],
    });
    const text = JSON.stringify(result.doc);
    expect(text).not.toContain("nope");
    expect(text).toContain("内层");
  });

  it("空内容落到空段落", () => {
    const result = repairDoc(editorSchema(), { type: "doc", content: [] });
    expect(result.doc.content?.[0]?.type).toBe("paragraph");
  });

  it("timelineBoard 是合法块，修复后保留", () => {
    const result = repairDoc(editorSchema(), {
      type: "doc",
      content: [{ type: "timelineBoard", attrs: { key: "main" } }],
    });
    expect(result.doc.content?.[0]?.type).toBe("timelineBoard");
  });
});
