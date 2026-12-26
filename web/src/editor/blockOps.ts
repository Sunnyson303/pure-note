// 块操作：删除、复制、上下移、转换类型。都走一次事务，一次撤销即可还原。

import type { Editor } from "@tiptap/core";

export interface BlockRef {
  pos: number;
  size: number;
}

export type ConvertKind =
  | "paragraph"
  | "h1"
  | "h2"
  | "h3"
  | "bullet"
  | "ordered"
  | "todo"
  | "quote"
  | "code";

export const CONVERT_LABELS: Record<ConvertKind, string> = {
  paragraph: "正文",
  h1: "标题 1",
  h2: "标题 2",
  h3: "标题 3",
  bullet: "无序列表",
  ordered: "有序列表",
  todo: "待办",
  quote: "引用",
  code: "代码块",
};

export const CONVERT_KINDS: ConvertKind[] = [
  "paragraph",
  "h1",
  "h2",
  "h3",
  "bullet",
  "ordered",
  "todo",
  "quote",
  "code",
];

export function deleteBlock(editor: Editor, b: BlockRef): void {
  editor.chain().focus().deleteRange({ from: b.pos, to: b.pos + b.size }).run();
}

export function duplicateBlock(editor: Editor, b: BlockRef): void {
  const node = editor.state.doc.nodeAt(b.pos);
  if (!node) return;
  editor.chain().focus().insertContentAt(b.pos + b.size, node.toJSON()).run();
}

export function moveBlock(editor: Editor, b: BlockRef, dir: "up" | "down"): boolean {
  const { state, view } = editor;
  const doc = state.doc;
  const $pos = doc.resolve(b.pos);
  const parent = $pos.parent;
  const index = $pos.index();
  const target = dir === "up" ? index - 1 : index + 1;
  if (target < 0 || target >= parent.childCount) return false;
  const sibling = parent.child(target);
  const node = doc.nodeAt(b.pos);
  if (!node) return false;
  const tr = state.tr;
  if (dir === "up") {
    tr.delete(b.pos, b.pos + b.size);
    tr.insert(b.pos - sibling.nodeSize, node);
  } else {
    tr.delete(b.pos, b.pos + b.size);
    tr.insert(b.pos + sibling.nodeSize, node);
  }
  view.dispatch(tr.scrollIntoView());
  return true;
}

export function convertBlock(editor: Editor, b: BlockRef, kind: ConvertKind): void {
  const chain = editor.chain().focus().setTextSelection(b.pos + 1);
  switch (kind) {
    case "paragraph":
      chain.setParagraph().run();
      break;
    case "h1":
      chain.setHeading({ level: 1 }).run();
      break;
    case "h2":
      chain.setHeading({ level: 2 }).run();
      break;
    case "h3":
      chain.setHeading({ level: 3 }).run();
      break;
    case "bullet":
      chain.toggleBulletList().run();
      break;
    case "ordered":
      chain.toggleOrderedList().run();
      break;
    case "todo":
      chain.toggleTaskList().run();
      break;
    case "quote":
      chain.toggleBlockquote().run();
      break;
    case "code":
      chain.toggleCodeBlock().run();
      break;
  }
}

export function selectBlock(editor: Editor, b: BlockRef): void {
  editor.chain().focus().setNodeSelection(b.pos).run();
}
