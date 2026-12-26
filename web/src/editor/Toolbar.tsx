// 选中文字的浮动工具栏：加粗/斜体/下划线/删除线/行内代码、颜色面板、链接面板。

import { useRef, useState } from "react";
import type { Editor } from "@tiptap/core";
import { useDismiss } from "../lib/useDismiss";

const TEXT_COLORS: { name: string; value: string }[] = [
  { name: "默认", value: "" },
  { name: "灰色", value: "#787774" },
  { name: "红色", value: "#e03e3e" },
  { name: "橙色", value: "#d9730d" },
  { name: "绿色", value: "#0f7b6c" },
  { name: "蓝色", value: "#0b6e99" },
  { name: "紫色", value: "#6940a5" },
];

const BACKGROUND_COLORS: { name: string; value: string }[] = [
  { name: "无", value: "" },
  { name: "黄色", value: "#fbf3db" },
  { name: "红色", value: "#fdebec" },
  { name: "绿色", value: "#dbeddb" },
  { name: "蓝色", value: "#ddebf1" },
  { name: "紫色", value: "#eae4f2" },
];

export function normalizeLink(input: string): string | null {
  const v = input.trim();
  if (!v) return null;
  if (/^(https?:|mailto:|\/(?!\/)|#)/i.test(v)) return v;
  if (/^[\w-]+(\.[\w-]+)+(\/\S*)?$/.test(v)) return `https://${v}`;
  return null;
}

export function Toolbar({ editor }: { editor: Editor }) {
  const [panel, setPanel] = useState<"color" | "link" | null>(null);
  const [linkInput, setLinkInput] = useState("");
  const [linkError, setLinkError] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);

  useDismiss([rootRef], () => setPanel(null), panel !== null);

  const togglePanel = (next: "color" | "link") => {
    setPanel((current) => (current === next ? null : next));
  };

  const openLinkPanel = () => {
    const href = editor.getAttributes("link").href;
    setLinkInput(typeof href === "string" ? href : "");
    setLinkError(null);
    togglePanel("link");
  };

  const applyLink = () => {
    if (linkInput.trim() === "") {
      editor.chain().focus().extendMarkRange("link").unsetLink().run();
      setPanel(null);
      return;
    }
    const href = normalizeLink(linkInput);
    if (href === null) {
      setLinkError("只支持 http、https、mailto 链接");
      return;
    }
    editor.chain().focus().extendMarkRange("link").setLink({ href }).run();
    setPanel(null);
  };

  const button = (label: string, active: boolean, action: () => void, testId?: string) => (
    <button
      type="button"
      className={`tb-btn ${active ? "active" : ""}`}
      aria-pressed={active}
      aria-label={label}
      title={label}
      data-testid={testId}
      onMouseDown={(event) => event.preventDefault()}
      onClick={action}
    >
      {label}
    </button>
  );

  return (
    <div
      className="toolbar"
      role="toolbar"
      aria-label="文字格式"
      ref={rootRef}
      onMouseDown={(event) => event.stopPropagation()}
    >
      {button("B", editor.isActive("bold"), () => editor.chain().focus().toggleBold().run(), "tb-bold")}
      {button("I", editor.isActive("italic"), () => editor.chain().focus().toggleItalic().run())}
      {button("U", editor.isActive("underline"), () => editor.chain().focus().toggleUnderline().run())}
      {button("S", editor.isActive("strike"), () => editor.chain().focus().toggleStrike().run())}
      {button("</>", editor.isActive("code"), () => editor.chain().focus().toggleCode().run())}
      {button("A", panel === "color", () => togglePanel("color"), "tb-color")}
      {button("链接", panel === "link", openLinkPanel, "tb-link")}

      {panel === "color" ? (
        <div className="tb-panel" data-testid="color-panel">
          <div className="swatch-row">
            {TEXT_COLORS.map((color) => (
              <button
                key={`text-${color.name}`}
                type="button"
                className="swatch"
                aria-label={`文字${color.name}`}
                title={`文字${color.name}`}
                style={{ color: color.value || "inherit" }}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => {
                  if (color.value === "") editor.chain().focus().unsetColor().run();
                  else editor.chain().focus().setColor(color.value).run();
                }}
              >
                A
              </button>
            ))}
          </div>
          <div className="swatch-row">
            {BACKGROUND_COLORS.map((color) => (
              <button
                key={`bg-${color.name}`}
                type="button"
                className="swatch"
                aria-label={`背景${color.name}`}
                title={`背景${color.name}`}
                style={{ background: color.value || "transparent" }}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => {
                  if (color.value === "") editor.chain().focus().unsetHighlight().run();
                  else editor.chain().focus().setHighlight({ color: color.value }).run();
                }}
              >
                A
              </button>
            ))}
          </div>
        </div>
      ) : null}

      {panel === "link" ? (
        <div className="tb-panel" data-testid="link-panel">
          <input
            autoFocus
            placeholder="https://example.com"
            aria-label="链接地址"
            aria-invalid={linkError !== null}
            value={linkInput}
            onChange={(event) => setLinkInput(event.target.value)}
            onKeyDown={(event) => {
              event.stopPropagation();
              if (event.nativeEvent.isComposing) return;
              if (event.key === "Enter") {
                event.preventDefault();
                applyLink();
              } else if (event.key === "Escape") {
                setPanel(null);
              }
            }}
          />
          <button
            type="button"
            className="btn primary"
            onMouseDown={(event) => event.preventDefault()}
            onClick={applyLink}
          >
            确定
          </button>
          {linkError ? (
            <div className="link-error" role="alert">
              {linkError}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
