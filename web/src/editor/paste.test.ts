// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { looksLikeMarkdown, sanitizeHtml } from "./paste";

describe("looksLikeMarkdown", () => {
  it("常见 Markdown 判定为真", () => {
    for (const text of ["# 标题", "- 列表项", "1. 有序", "> 引用", "```js\nx\n```", "----", "[链接](https://a.b)", "![alt](x.png)", "**粗**"]) {
      expect(looksLikeMarkdown(text), text).toBe(true);
    }
  });

  it("普通文字、单个星号与短文本不算", () => {
    expect(looksLikeMarkdown("普通文字")).toBe(false);
    expect(looksLikeMarkdown("a * b")).toBe(false);
    expect(looksLikeMarkdown("#标题")).toBe(false);
    expect(looksLikeMarkdown("abc")).toBe(false);
    expect(looksLikeMarkdown("hi")).toBe(false);
  });
});

describe("sanitizeHtml", () => {
  it("脚本、样式等内容整体丢弃", () => {
    const out = sanitizeHtml('<p>ok</p><script>window.__xss=1</script><style>body{}</style>');
    expect(out).toContain("ok");
    expect(out.toLowerCase()).not.toContain("script");
  });

  it("危险链接去掉 href，安全链接加 rel 与 target", () => {
    const bad = sanitizeHtml('<a href="javascript:alert(1)">x</a>');
    expect(bad).not.toContain("javascript:");
    expect(bad).toContain("x");
    const good = sanitizeHtml('<a href="https://example.com">y</a>');
    expect(good).toContain('rel="noopener noreferrer"');
    expect(good).toContain('target="_blank"');
  });

  it("外链图片丢弃，本机附件图片保留并规范化", () => {
    expect(sanitizeHtml('<img src="https://evil/track.png">')).not.toContain("img");
    const hash = "a".repeat(64);
    const out = sanitizeHtml(`<img src="/api/v1/attachments/${hash}" alt="图" onclick="x">`);
    expect(out).toContain(`src="attachment://${hash}"`);
    expect(out).toContain('alt="图"');
    expect(out).not.toContain("onclick");
  });

  it("页面链接按 id 重建，不信任原有子节点", () => {
    const id = "3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b";
    const out = sanitizeHtml(`<span data-page-link="${id}" data-label="标签"><b>忽略</b></span>`);
    expect(out).toContain(`data-page-link="${id}"`);
    expect(out).toContain("标签");
    expect(out).not.toContain("忽略");
  });

  it("只保留白名单属性，其他一律丢弃", () => {
    const out = sanitizeHtml('<p style="color:red" onclick="x" data-x="1">文本</p>');
    expect(out).toContain("文本");
    expect(out).not.toContain("onclick");
    expect(out).not.toContain("style");
  });

  it("div/span/label 换成 span；待办 checkbox 保留", () => {
    const out = sanitizeHtml('<div><label><input type="checkbox" checked>勾</label></div>');
    expect(out).not.toContain("<div");
    expect(out).not.toContain("<label");
    expect(out).toContain('type="checkbox"');
    expect(out).toContain("checked");
  });
});
