// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";
import { clearDraft, draftDiffers, loadDraft, saveDraft } from "./drafts";
import { resetForTest } from "./transfer";

describe("drafts", () => {
  beforeEach(() => {
    localStorage.clear();
    resetForTest();
  });

  it("saveDraft / loadDraft 往返并带基准版本", () => {
    saveDraft("p1", { title: "标题" }, 3);
    const loaded = loadDraft("p1");
    expect(loaded?.draft).toEqual({ title: "标题" });
    expect(loaded?.baseVersion).toBe(3);
  });

  it("空草稿或 null 会删除键", () => {
    saveDraft("p1", { title: "x" }, 1);
    saveDraft("p1", {}, 1);
    expect(loadDraft("p1")).toBeNull();
    saveDraft("p1", { title: "x" }, 1);
    saveDraft("p1", null, 1);
    expect(localStorage.getItem("pure-note:draft:p1")).toBeNull();
    clearDraft("p1");
  });

  it("结构不合法返回 null", () => {
    localStorage.setItem("pure-note:draft:p1", "not json");
    expect(loadDraft("p1")).toBeNull();
    localStorage.setItem("pure-note:draft:p1", JSON.stringify({ draft: "x", baseVersion: 1 }));
    expect(loadDraft("p1")).toBeNull();
    localStorage.setItem("pure-note:draft:p1", JSON.stringify({ draft: {}, baseVersion: "1" }));
    expect(loadDraft("p1")).toBeNull();
  });

  it("draftDiffers 只比较草稿里出现的字段，null 按空串", () => {
    const page = { title: "a", props: null, icon: null, cover: null, content: "{}" };
    expect(draftDiffers({ title: "a" }, page)).toBe(false);
    expect(draftDiffers({ title: "b" }, page)).toBe(true);
    expect(draftDiffers({ props: "" }, page)).toBe(false);
    expect(draftDiffers({ icon: "fa:solid:house" }, page)).toBe(true);
    expect(draftDiffers({ plain_text: "x" }, page)).toBe(false);
  });
});
