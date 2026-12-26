// 文档修复：把服务端内容交给编辑器前，尽量保留文字、修成合法 schema 结构。

import { getSchema } from "@tiptap/core";
import type { JSONContent } from "@tiptap/core";
import type { NodeType, Schema } from "@tiptap/pm/model";
import { buildExtensions } from "./extensions";
import type { EditorHooks } from "./extensions";

let cachedSchema: Schema | null = null;

export function editorSchema(): Schema {
  if (!cachedSchema) {
    const hooks: EditorHooks = {
      onRetry: () => undefined,
      onDiscard: () => undefined,
      slash: { pickImage: () => undefined },
      openPage: () => undefined,
      board: { pageId: "", onNotify: () => undefined },
    };
    cachedSchema = getSchema(buildExtensions(hooks));
  }
  return cachedSchema;
}

export function loadContent(content: string): JSONContent | "" {
  let parsed: unknown;
  try {
    parsed = JSON.parse(content);
  } catch {
    return "";
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return "";
  if (Object.keys(parsed).length === 0) return "";
  if ((parsed as { type?: unknown }).type !== "doc") return "";
  return repairDoc(editorSchema(), parsed as JSONContent).doc;
}

function collectText(node: JSONContent): string {
  if (typeof node.text === "string") return node.text;
  return (node.content ?? [])
    .map(collectText)
    .filter((text) => text.length > 0)
    .join(" ");
}

function isValidJSON(schema: Schema, json: JSONContent): boolean {
  try {
    const node = schema.nodeFromJSON(json);
    node.check();
    return true;
  } catch {
    return false;
  }
}

function textOnly(doc: JSONContent): JSONContent {
  const text = collectText(doc).trim();
  return {
    type: "doc",
    content: [
      text
        ? { type: "paragraph", content: [{ type: "text", text }] }
        : { type: "paragraph" },
    ],
  };
}

export function repairDoc(schema: Schema, doc: JSONContent): { doc: JSONContent; repaired: boolean } {
  if (doc.type === "doc" && isValidJSON(schema, doc)) return { doc, repaired: false };
  const fixed: JSONContent = {
    type: "doc",
    content: fixChildren(schema, schema.topNodeType, doc.content ?? []),
  };
  if (isValidJSON(schema, fixed)) return { doc: fixed, repaired: true };
  return { doc: textOnly(doc), repaired: true };
}

function fixChildren(schema: Schema, parentType: NodeType, children: JSONContent[]): JSONContent[] {
  const out: JSONContent[] = [];
  let inlineRun: JSONContent[] = [];
  const flushInline = () => {
    if (inlineRun.length === 0) return;
    out.push({ type: "paragraph", content: inlineRun });
    inlineRun = [];
  };
  for (const child of children) {
    const nodeType = child.type ? schema.nodes[child.type] : undefined;
    if (!nodeType) continue;
    if (parentType.inlineContent) {
      if (nodeType.isInline) {
        out.push(child.type === "text" ? { ...child, text: child.text ?? "" } : child);
      } else {
        const text = collectText(child).trim();
        if (text) out.push({ type: "text", text });
      }
      continue;
    }
    if (nodeType.isInline) {
      inlineRun.push(child.type === "text" ? { ...child, text: child.text ?? "" } : child);
      continue;
    }
    flushInline();
    const fixed: JSONContent = { ...child };
    if (child.content) fixed.content = fixChildren(schema, nodeType, child.content);
    if (isValidJSON(schema, fixed)) {
      out.push(fixed);
    } else {
      const text = collectText(child).trim();
      if (text) out.push({ type: "paragraph", content: [{ type: "text", text }] });
    }
  }
  flushInline();
  return out;
}
