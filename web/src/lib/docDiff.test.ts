import { describe, expect, it } from "vitest";
import { diffLines, docLines, foldDiff } from "./docDiff";

describe("docLines", () => {
  it("把各类块转成文字行", () => {
    const doc = {
      type: "doc",
      content: [
        { type: "heading", attrs: { level: 2 }, content: [{ type: "text", text: "标题" }] },
        { type: "paragraph", content: [{ type: "text", text: "a" }, { type: "hardBreak" }, { type: "text", text: "b" }] },
        { type: "codeBlock", content: [{ type: "text", text: "x\ny" }] },
        { type: "imageBlock", attrs: { alt: "图" } },
        { type: "horizontalRule" },
        { type: "blockquote", content: [{ type: "paragraph", content: [{ type: "text", text: "引" }] }] },
        { type: "paragraph", content: [{ type: "pageLink", attrs: { label: "链接" } }] },
        { type: "taskList", content: [
          { type: "taskItem", attrs: { checked: true }, content: [{ type: "paragraph", content: [{ type: "text", text: "完成" }] }] },
          { type: "taskItem", attrs: { checked: false }, content: [{ type: "paragraph", content: [{ type: "text", text: "未完成" }] }] },
        ] },
      ],
    };
    const lines = docLines(JSON.stringify(doc));
    expect(lines).toEqual([
      "## 标题",
      "a b",
      "｜x",
      "｜y",
      "［图片：图］",
      "———",
      "> 引",
      "「链接」",
      "☑ 完成",
      "☐ 未完成",
    ]);
  });

  it("不是合法 JSON 或 doc 返回空数组", () => {
    expect(docLines("bad")).toEqual([]);
    expect(docLines("{}")).toEqual([]);
    expect(docLines("[]")).toEqual([]);
  });
});

describe("diffLines", () => {
  it("相同内容全部是 same", () => {
    expect(diffLines(["a", "b"], ["a", "b"])).toEqual([
      { kind: "same", text: "a" },
      { kind: "same", text: "b" },
    ]);
  });

  it("输出 theirs 与 mine 的差异", () => {
    const out = diffLines(["a", "b", "c"], ["a", "x", "c"]);
    expect(out.filter((l) => l.kind === "theirs").map((l) => l.text)).toEqual(["b"]);
    expect(out.filter((l) => l.kind === "mine").map((l) => l.text)).toEqual(["x"]);
    expect(out[0]).toEqual({ kind: "same", text: "a" });
    expect(out[out.length - 1]).toEqual({ kind: "same", text: "c" });
  });

  it("只把首尾相同行包在前面，中间做 LCS", () => {
    const out = diffLines(["a", "b", "c", "d"], ["a", "c", "d", "e"]);
    expect(out[0]).toEqual({ kind: "same", text: "a" });
    expect(out[1]).toEqual({ kind: "theirs", text: "b" });
    expect(out[out.length - 1]).toEqual({ kind: "mine", text: "e" });
  });
});

describe("foldDiff", () => {
  it("中间长段相同行折叠，保留上下文", () => {
    const lines = [
      { kind: "mine" as const, text: "lead" },
      ...Array.from({ length: 10 }, (_, i) => ({ kind: "same" as const, text: `s${i}` })),
      { kind: "theirs" as const, text: "t" },
    ];
    const out = foldDiff(lines, 1);
    expect(out[0]).toEqual({ kind: "mine", text: "lead" });
    expect(out[1]).toEqual({ kind: "same", text: "s0" });
    expect(out[2]).toMatchObject({ kind: "fold" });
    expect(out[3]).toEqual({ kind: "same", text: "s9" });
    expect(out[4]).toEqual({ kind: "theirs", text: "t" });
  });

  it("开头与结尾的相同段不保留上下文", () => {
    const lines = [
      ...Array.from({ length: 4 }, (_, i) => ({ kind: "same" as const, text: `a${i}` })),
      { kind: "mine" as const, text: "x" },
      ...Array.from({ length: 4 }, (_, i) => ({ kind: "same" as const, text: `b${i}` })),
    ];
    const out = foldDiff(lines);
    expect(out[0]).toMatchObject({ kind: "fold" });
    expect(out[1]).toEqual({ kind: "same", text: "a3" });
    expect(out[2]).toEqual({ kind: "mine", text: "x" });
    expect(out[3]).toEqual({ kind: "same", text: "b0" });
    expect(out[out.length - 1]).toMatchObject({ kind: "fold" });
  });

  it("只有一行的相同段不折叠", () => {
    const out = foldDiff([{ kind: "same", text: "a" }, { kind: "mine", text: "x" }]);
    expect(out).toEqual([{ kind: "same", text: "a" }, { kind: "mine", text: "x" }]);
  });
});
