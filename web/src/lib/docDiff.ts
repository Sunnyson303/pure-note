// 冲突界面用的文档转文字与行级差异。只处理文字，不渲染 HTML。

type JsonNode = {
  type?: string;
  text?: string;
  attrs?: Record<string, unknown>;
  content?: JsonNode[];
};

const MAX_LABEL = 200;

function clip(value: string): string {
  return value.length > MAX_LABEL ? value.slice(0, MAX_LABEL) : value;
}

function labelOf(node: JsonNode): string {
  const value = node.attrs?.label;
  return typeof value === "string" ? value : "";
}

function inlineText(node: JsonNode): string {
  if (node.type === "text") return node.text ?? "";
  if (node.type === "hardBreak") return " ";
  if (node.type === "pageLink") return `「${clip(labelOf(node) || "无标题")}」`;
  if (node.type === "imageBlock") {
    const alt = node.attrs?.alt;
    return `［图片：${clip(typeof alt === "string" ? alt : "")}］`;
  }
  return (node.content ?? []).map(inlineText).join("");
}

function walkBlock(node: JsonNode, indent: string, out: string[]): void {
  switch (node.type) {
    case "heading": {
      const level = typeof node.attrs?.level === "number" ? node.attrs.level : 1;
      const clamped = Math.min(6, Math.max(1, Math.floor(level)));
      out.push(`${indent}${"#".repeat(clamped)} ${inlineText(node)}`);
      break;
    }
    case "paragraph":
    case "detailsSummary":
      out.push(indent + inlineText(node));
      break;
    case "codeBlock": {
      const text = inlineText(node);
      const lines = text.split("\n");
      for (const line of lines) out.push(`${indent}｜${line}`);
      break;
    }
    case "imageBlock": {
      const alt = node.attrs?.alt;
      out.push(`${indent}［图片：${clip(typeof alt === "string" ? alt : "")}］`);
      break;
    }
    case "horizontalRule":
      out.push(indent + "———");
      break;
    case "blockquote": {
      for (const child of node.content ?? []) walkBlock(child, indent + "> ", out);
      break;
    }
    case "bulletList":
    case "taskList":
    case "orderedList": {
      const items = node.content ?? [];
      let index = 1;
      for (const item of items) {
        const marker =
          node.type === "orderedList"
            ? `${index}. `
            : node.type === "taskList"
              ? item.attrs?.checked === true
                ? "☑ "
                : "☐ "
              : "• ";
        index += 1;
        const children = item.content ?? [];
        if (children.length === 0) {
          out.push(indent + marker.trimEnd());
          continue;
        }
        const [firstChild, ...rest] = children;
        if (firstChild) walkBlock(firstChild, indent + marker, out);
        for (const child of rest) walkBlock(child, indent + "  ", out);
      }
      break;
    }
    default: {
      for (const child of node.content ?? []) walkBlock(child, indent, out);
    }
  }
}

export function docLines(content: string): string[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(content);
  } catch {
    return [];
  }
  if (typeof parsed !== "object" || parsed === null) return [];
  const doc = parsed as JsonNode;
  if (doc.type !== "doc") return [];
  const out: string[] = [];
  for (const child of doc.content ?? []) walkBlock(child, "", out);
  return out;
}

export type DiffKind = "same" | "theirs" | "mine";
export interface DiffLine {
  kind: DiffKind;
  text: string;
}

function lcsDiff(a: string[], b: string[]): DiffLine[] {
  const out: DiffLine[] = [];
  if (a.length === 0) return b.map((text) => ({ kind: "mine", text }));
  if (b.length === 0) return a.map((text) => ({ kind: "theirs", text }));
  if (a.length * b.length > 4_000_000) {
    return [
      ...a.map((text) => ({ kind: "theirs" as const, text })),
      ...b.map((text) => ({ kind: "mine" as const, text })),
    ];
  }
  const cols = b.length + 1;
  const dp = new Uint32Array((a.length + 1) * cols);
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      dp[i * cols + j] =
        a[i] === b[j]
          ? (dp[(i + 1) * cols + j + 1] ?? 0) + 1
          : Math.max(dp[(i + 1) * cols + j] ?? 0, dp[i * cols + j + 1] ?? 0);
    }
  }
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    const ai = a[i] ?? "";
    const bj = b[j] ?? "";
    if (ai === bj) {
      out.push({ kind: "same", text: ai });
      i += 1;
      j += 1;
    } else if ((dp[(i + 1) * cols + j] ?? 0) >= (dp[i * cols + j + 1] ?? 0)) {
      out.push({ kind: "theirs", text: ai });
      i += 1;
    } else {
      out.push({ kind: "mine", text: bj });
      j += 1;
    }
  }
  while (i < a.length) {
    out.push({ kind: "theirs", text: a[i] ?? "" });
    i += 1;
  }
  while (j < b.length) {
    out.push({ kind: "mine", text: b[j] ?? "" });
    j += 1;
  }
  return out;
}

export function diffLines(theirs: string[], mine: string[]): DiffLine[] {
  let start = 0;
  while (start < theirs.length && start < mine.length && theirs[start] === mine[start]) {
    start += 1;
  }
  let end = 0;
  while (
    end < theirs.length - start &&
    end < mine.length - start &&
    theirs[theirs.length - 1 - end] === mine[mine.length - 1 - end]
  ) {
    end += 1;
  }
  const prefix: DiffLine[] = theirs.slice(0, start).map((text) => ({ kind: "same", text }));
  const suffix: DiffLine[] = theirs
    .slice(theirs.length - end)
    .map((text) => ({ kind: "same", text }));
  return [...prefix, ...lcsDiff(theirs.slice(start, theirs.length - end), mine.slice(start, mine.length - end)), ...suffix];
}

export interface FoldLine {
  kind: "fold";
  lines: string[];
}

export type FoldedDiffLine = DiffLine | FoldLine;

export function foldDiff(lines: DiffLine[], context = 1): FoldedDiffLine[] {
  const out: FoldedDiffLine[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line) break;
    if (line.kind !== "same") {
      out.push(line);
      i += 1;
      continue;
    }
    let j = i;
    while (j < lines.length && lines[j]?.kind === "same") j += 1;
    const run = lines.slice(i, j);
    const atStart = i === 0;
    const atEnd = j === lines.length;
    const prefix = atStart ? 0 : context;
    const suffix = atEnd ? 0 : context;
    const middle = run.length - prefix - suffix;
    if (middle > 1) {
      for (const item of run.slice(0, prefix)) out.push(item);
      out.push({ kind: "fold", lines: run.slice(prefix, run.length - suffix).map((r) => r.text) });
      for (const item of run.slice(run.length - suffix)) out.push(item);
    } else {
      for (const item of run) out.push(item);
    }
    i = j;
  }
  return out;
}
