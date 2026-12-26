// 代码块 NodeView：lowlight 高亮、语言选择、复制。

import { useRef, useState } from "react";
import { NodeViewContent, NodeViewWrapper } from "@tiptap/react";
import type { NodeViewProps } from "@tiptap/react";
import { Select } from "../components/Select";

export const LANGUAGES: { value: string; label: string }[] = [
  { value: "plaintext", label: "纯文本" },
  { value: "csharp", label: "C#" },
  { value: "javascript", label: "JavaScript" },
  { value: "swift", label: "Swift" },
  { value: "typescript", label: "TypeScript" },
  { value: "php", label: "PHP" },
  { value: "json", label: "JSON" },
  { value: "ruby", label: "Ruby" },
  { value: "html", label: "HTML" },
  { value: "perl", label: "Perl" },
  { value: "xml", label: "XML" },
  { value: "lua", label: "Lua" },
  { value: "css", label: "CSS" },
  { value: "r", label: "R" },
  { value: "scss", label: "SCSS" },
  { value: "bash", label: "Bash" },
  { value: "less", label: "Less" },
  { value: "shell", label: "Shell" },
  { value: "python", label: "Python" },
  { value: "sql", label: "SQL" },
  { value: "java", label: "Java" },
  { value: "yaml", label: "YAML" },
  { value: "kotlin", label: "Kotlin" },
  { value: "ini", label: "INI / TOML" },
  { value: "go", label: "Go" },
  { value: "markdown", label: "Markdown" },
  { value: "rust", label: "Rust" },
  { value: "diff", label: "Diff" },
  { value: "c", label: "C" },
  { value: "makefile", label: "Makefile" },
  { value: "cpp", label: "C++" },
  { value: "graphql", label: "GraphQL" },
];

export function CodeBlockView({ node, updateAttributes }: NodeViewProps) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const language = typeof node.attrs.language === "string" ? node.attrs.language : null;
  const value = language && LANGUAGES.some((item) => item.value === language) ? language : "plaintext";

  const onCopy = async () => {
    try {
      await navigator.clipboard.writeText(node.textContent);
      setCopied(true);
      if (timer.current !== null) clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1500);
    } catch {
      window.alert("无法写入剪贴板，请手动选中复制");
    }
  };

  return (
    <NodeViewWrapper className="code-block" data-testid="code-block">
      <div className="code-bar" contentEditable={false}>
        <Select
          label="代码语言"
          testId="code-lang"
          compact
          value={value}
          options={LANGUAGES}
          onChange={(next) => updateAttributes({ language: next })}
        />
        <button type="button" className="icon-btn" aria-label="复制代码" onClick={onCopy}>
          {copied ? "已复制" : "复制"}
        </button>
      </div>
      <pre>
        <NodeViewContent<"code"> as="code" />
      </pre>
    </NodeViewWrapper>
  );
}
